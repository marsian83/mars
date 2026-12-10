use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use mars_core_proto::paths;
use thiserror::Error;

pub const USAGE: &str =
    "usage: mars-core [--profile live|dev|test] [--dir PATH] [--allow MOD,...] \
[--modules MOD,...] [--observe]
       mars-core --print-idle-steps

  --profile   live (default; or MARS_CORE_PROFILE), dev (beside the live shell), test
  --dir       where the socket, front door and pidfile go (dev and test)
  --allow     dev: modules allowed to act (observe mode is lifted for them)
  --modules   run only these modules (test: default test,test2)
  --observe   test: observe mode, as dev has it
  --print-idle-steps  print hypridle's default idle steps (setup.sh writes them) and exit";

const LIVE_STALL_CHECK: Duration = Duration::from_millis(7500);
const TEST_STALL_CHECK: Duration = Duration::from_millis(200);
const TEST_MODULES: &str = "test,test2";

#[derive(Debug, Error)]
pub enum OptionsError {
    #[error("unknown profile {0:?}")]
    UnknownProfile(String),
    #[error("unknown MARS_CORE_PROFILE {0:?}")]
    UnknownEnvProfile(String),
    #[error("{0} needs a value")]
    MissingValue(String),
    #[error("help")]
    Help,
    #[error("unknown argument {0:?}")]
    UnknownArgument(String),
    #[error("--dir is for the dev and test profiles (live: MARS_CORE_DIR)")]
    DirOnLive,
    #[error("the test profile needs --dir")]
    TestWithoutDir,
    #[error(
        "power may write here (--allow power), so MARS_POWER_STATE_DIR must be inside {dir}, not {state_dir}"
    )]
    PowerStateOutside { dir: String, state_dir: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Live,
    Dev,
    Test,
}

impl FromStr for Profile {
    type Err = OptionsError;

    fn from_str(name: &str) -> Result<Profile, OptionsError> {
        match name {
            "live" => Ok(Profile::Live),
            "dev" => Ok(Profile::Dev),
            "test" => Ok(Profile::Test),
            other => Err(OptionsError::UnknownProfile(other.to_string())),
        }
    }
}

impl Profile {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Profile::Live => "live",
            Profile::Dev => "dev",
            Profile::Test => "test",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    pub profile: Profile,
    pub dir: PathBuf,
    pub socket: PathBuf,
    pub front: PathBuf,
    pub pidfile: PathBuf,
    pub observe: bool,
    pub allow: BTreeSet<String>,
    pub modules: Option<BTreeSet<String>>,
    pub die_with_parent: bool,
    pub stall_check: Duration,
}

#[derive(Default)]
struct Args {
    profile: Option<Profile>,
    dir: Option<PathBuf>,
    allow: BTreeSet<String>,
    modules: Option<BTreeSet<String>>,
    observe: bool,
}

impl Args {
    fn parse() -> Result<Args, OptionsError> {
        let mut parsed = Args::default();
        let mut args = env::args().skip(1);
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .ok_or_else(|| OptionsError::MissingValue(arg.clone()))
            };
            match arg.as_str() {
                "--profile" => parsed.profile = Some(value()?.parse()?),
                "--dir" => parsed.dir = Some(PathBuf::from(value()?)),
                "--allow" => parsed.allow = split(&value()?),
                "--modules" => parsed.modules = Some(split(&value()?)),
                "--observe" => parsed.observe = true,
                "-h" | "--help" => return Err(OptionsError::Help),
                other => return Err(OptionsError::UnknownArgument(other.to_string())),
            }
        }
        Ok(parsed)
    }
}

fn profile_from_env() -> Result<Profile, OptionsError> {
    match env::var("MARS_CORE_PROFILE").ok().as_deref() {
        None | Some("") => Ok(Profile::Live),
        Some(name) => name
            .parse()
            .map_err(|_| OptionsError::UnknownEnvProfile(name.to_string())),
    }
}

impl Options {
    #[must_use]
    pub fn shell_runtime_dir(&self) -> PathBuf {
        let base = match self.profile {
            Profile::Live => paths::runtime_dir(),
            Profile::Dev | Profile::Test => self.dir.clone(),
        };
        base.join("mars-shell")
    }

    pub fn from_args() -> Result<Options, OptionsError> {
        let args = Args::parse()?;
        let profile = match args.profile {
            Some(profile) => profile,
            None => profile_from_env()?,
        };
        match profile {
            Profile::Live => Options::live(args),
            Profile::Dev | Profile::Test => Options::scratch(profile, args),
        }
    }

    fn live(args: Args) -> Result<Options, OptionsError> {
        if args.dir.is_some() {
            return Err(OptionsError::DirOnLive);
        }
        let runtime = paths::runtime_dir();
        let dir = paths::live_dir();
        Ok(Options {
            profile: Profile::Live,
            socket: dir.join(paths::SOCKET),
            front: runtime.join("mars-shell.sock"),
            pidfile: runtime.join("mars-core.pid"),
            dir,
            observe: false,
            allow: args.allow,
            modules: args.modules,
            die_with_parent: false,
            stall_check: LIVE_STALL_CHECK,
        })
    }

    fn scratch(profile: Profile, args: Args) -> Result<Options, OptionsError> {
        let test = profile == Profile::Test;
        let dir = match (args.dir, test) {
            (Some(dir), _) => dir,
            (None, false) => paths::dev_dir(),
            (None, true) => return Err(OptionsError::TestWithoutDir),
        };
        Ok(Options {
            profile,
            socket: dir.join(paths::SOCKET),
            front: dir.join("front.sock"),
            pidfile: dir.join("core.pid"),
            dir,
            observe: !test || args.observe,
            allow: args.allow,
            modules: args.modules.or_else(|| test.then(|| split(TEST_MODULES))),
            die_with_parent: test,
            stall_check: if test {
                TEST_STALL_CHECK
            } else {
                LIVE_STALL_CHECK
            },
        })
    }

    #[must_use]
    pub fn may_act(&self, id: &str) -> bool {
        !self.observe || self.allow.contains(id)
    }

    pub fn check_writes(&self) -> Result<(), OptionsError> {
        if self.profile != Profile::Dev || !self.may_act("power") || !self.wants("power") {
            return Ok(());
        }
        let Some(state_dir) = env::var_os("MARS_POWER_STATE_DIR").filter(|value| !value.is_empty())
        else {
            return Ok(());
        };
        let state_dir = PathBuf::from(state_dir);
        if is_inside(&state_dir, &self.dir) {
            Ok(())
        } else {
            Err(OptionsError::PowerStateOutside {
                dir: self.dir.display().to_string(),
                state_dir: state_dir.display().to_string(),
            })
        }
    }

    #[must_use]
    pub fn wants(&self, id: &str) -> bool {
        self.modules
            .as_ref()
            .is_none_or(|modules| modules.contains(id))
    }

    pub fn export_env(&self) -> io::Result<()> {
        if self.profile == Profile::Live {
            return Ok(());
        }
        for (var, sub) in [("XDG_STATE_HOME", "state"), ("XDG_CACHE_HOME", "cache")] {
            let path = self.dir.join(sub);
            fs::create_dir_all(&path)?;
            let users_own = env::var_os(var).unwrap_or_default();
            // SAFETY: called from main before the runtime or any other thread starts.
            unsafe {
                env::set_var(format!("MARS_CORE_USER_{var}"), users_own);
                env::set_var(var, path);
            }
        }
        Ok(())
    }
}

fn is_inside(path: &Path, base: &Path) -> bool {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let base = fs::canonicalize(base).unwrap_or_else(|_| base.to_path_buf());
    path.starts_with(base) && !path.components().any(|part| part == Component::ParentDir)
}

#[must_use]
pub fn user_dir(var: &str) -> Option<OsString> {
    match env::var_os(format!("MARS_CORE_USER_{var}")) {
        Some(value) if value.is_empty() => None,
        Some(value) => Some(value),
        None => env::var_os(var),
    }
}

fn split(list: &str) -> BTreeSet<String> {
    list.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect()
}
