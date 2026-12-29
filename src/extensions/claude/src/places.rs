use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

use crate::util::desktop;

const OWN_FOLDER: &str = "mars-ext-claude";
const REMOTE_FOLDERS: &str = "mars/claude/remote-folders.json";
const CLAUDE_JSON: &str = ".claude.json";

#[derive(Clone, Debug)]
pub struct Places {
    pub claude_config: PathBuf,
    pub claude_json: PathBuf,
    pub home: PathBuf,
    pub state: PathBuf,
    pub remote_folders: PathBuf,
    pub runtime: PathBuf,
    pub data_dirs: Vec<PathBuf>,
    pub program_dirs: Vec<PathBuf>,
}

impl Places {
    #[must_use]
    pub fn from_env() -> Places {
        let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
        let runtime = set("XDG_RUNTIME_DIR").map_or_else(
            || PathBuf::from(format!("/run/user/{}", rustix::process::getuid().as_raw())),
            PathBuf::from,
        );
        let data_home =
            set("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from);
        let state_home =
            set("XDG_STATE_HOME").map_or_else(|| home.join(".local/state"), PathBuf::from);
        let claude_config = set("CLAUDE_CONFIG_DIR").map(PathBuf::from);
        let listed_data_dirs = env::var("XDG_DATA_DIRS").ok();
        Places {
            claude_json: claude_config.as_ref().unwrap_or(&home).join(CLAUDE_JSON),
            claude_config: claude_config.unwrap_or_else(|| home.join(".claude")),
            remote_folders: state_home.join(REMOTE_FOLDERS),
            state: set("RUNTIME_DIRECTORY").map_or_else(|| runtime.join(OWN_FOLDER), PathBuf::from),
            data_dirs: desktop::data_dirs(&data_home, listed_data_dirs.as_deref()),
            program_dirs: env::var_os("PATH")
                .map_or_else(Vec::new, |path| env::split_paths(&path).collect()),
            runtime,
            home,
        }
    }
}

fn set(name: &str) -> Option<OsString> {
    env::var_os(name).filter(|value| !value.is_empty())
}
