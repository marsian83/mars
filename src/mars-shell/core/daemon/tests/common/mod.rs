pub mod application;
pub mod bluez;
pub mod demo;
pub mod files;
pub mod fprintd;
pub mod game;
pub mod gamer;
pub mod hyprland;
pub mod link;
pub mod mpris;
pub mod power;
pub mod screens;
pub mod terminal;
pub mod timedate;
pub mod user_manager;
pub mod wayland;

use std::env;
use std::fs;
use std::fs::File;
use std::ops::Deref;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Child;
use std::process::Command;
use std::process::Stdio;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use mars_core_proto::FromCore;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use mars_core_proto::{Msg, Role};
use rustix::process::Pid;
use rustix::process::Signal;

pub const SHORT_WAIT: Duration = Duration::from_secs(2);
pub const LONG_WAIT: Duration = Duration::from_secs(5);
pub const SAVED_WITHIN: Duration = Duration::from_secs(30);
pub const GIVES_UP_AFTER: Duration = Duration::from_mins(1);
const STARTUP_LIMIT: Duration = Duration::from_secs(5);
const STARTUP_POLL: Duration = Duration::from_millis(10);
const STOP_LIMIT: Duration = Duration::from_secs(3);
const STOP_POLL: Duration = Duration::from_millis(5);
const EVENTUALLY_POLL: Duration = Duration::from_millis(20);
pub const DEAD_BUS: &str = "unix:path=/nonexistent";
const NO_DISPLAY: &str = "mars-core-test-no-display";
const NO_GH_ACCOUNT: &str = "gh-signed-out";
const EMPTY_PREFIX: &str = "empty-prefix";
const NO_RECORDED_ANSWERS: &str = "no-recorded-answers";
const OWN_HOME: &str = "home";
const IN_MEMORY: &str = "/dev/shm";
const USER_FOLDERS: [&str; 4] = [
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
];

static NEXT_CORE_NUMBER: AtomicU32 = AtomicU32::new(0);

pub struct Core {
    pub dir: PathBuf,
    args: Vec<String>,
    env: Vec<(String, String)>,
    child: Option<Child>,
}

impl Core {
    #[must_use]
    pub fn start(args: &[&str]) -> Core {
        Core::start_with(args, &[])
    }

    #[must_use]
    pub fn start_with(args: &[&str], env: &[(&str, &str)]) -> Core {
        let dir = scratch().join(format!(
            "mars-core-test-{}-{}",
            process::id(),
            NEXT_CORE_NUMBER.fetch_add(1, Ordering::Relaxed)
        ));
        remove_dir_if_present(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut core = Core {
            dir,
            args: args.iter().map(ToString::to_string).collect(),
            env: env
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            child: None,
        };
        core.spawn();
        core
    }

    #[must_use]
    pub fn own_home(&self) -> PathBuf {
        self.dir.join(OWN_HOME)
    }

    fn spawn(&mut self) {
        let log = File::create(self.dir.join("core.log")).unwrap();
        let empty_prefix = self.dir.join(EMPTY_PREFIX);
        fs::create_dir_all(&empty_prefix).unwrap();
        let own_home = self.own_home();
        fs::create_dir_all(&own_home).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_mars-core"));
        for folder in USER_FOLDERS {
            command.env_remove(folder);
        }
        command
            .args(["--profile", "test", "--dir"])
            .arg(&self.dir)
            .args(&self.args)
            .env("MARS_CORE_LOG", "info")
            .env("DBUS_SESSION_BUS_ADDRESS", DEAD_BUS)
            .env_remove("HYPRLAND_INSTANCE_SIGNATURE")
            .env("WAYLAND_DISPLAY", NO_DISPLAY)
            .env_remove("DISPLAY")
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env("GH_CONFIG_DIR", self.dir.join(NO_GH_ACCOUNT))
            .env("MARS_PREFIX", empty_prefix)
            .env("MARS_CORE_HTTP_REPLAY", self.dir.join(NO_RECORDED_ANSWERS))
            .env("HOME", own_home)
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log);
        self.child = Some(command.spawn().expect("mars-core starts"));
        let deadline = Instant::now() + STARTUP_LIMIT;
        while Client::connect(&self.socket(), Role::Ctl).is_err() {
            assert!(
                Instant::now() < deadline,
                "core didn't come up: {}",
                self.log()
            );
            thread::sleep(STARTUP_POLL);
        }
    }

    #[must_use]
    pub fn socket(&self) -> PathBuf {
        self.dir.join("core.sock")
    }

    #[must_use]
    pub fn front(&self) -> PathBuf {
        self.dir.join("front.sock")
    }

    #[must_use]
    pub fn client(&self, role: Role) -> Client {
        Client::connect(&self.socket(), role).expect("connects")
    }

    #[must_use]
    pub fn pid(&self) -> u32 {
        self.child.as_ref().expect("the core is running").id()
    }

    #[must_use]
    pub fn log(&self) -> String {
        fs::read_to_string(self.dir.join("core.log")).unwrap_or_default()
    }

    pub fn restart(&mut self) {
        self.stop();
        self.spawn();
    }

    pub fn stop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        terminate_if_running(&child);
        let deadline = Instant::now() + STOP_LIMIT;
        while matches!(child.try_wait(), Ok(None)) {
            if Instant::now() > deadline {
                kill_if_running(&mut child);
                return;
            }
            thread::sleep(STOP_POLL);
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        self.stop();
        remove_dir_if_present(&self.dir);
    }
}

fn terminate_if_running(child: &Child) {
    let pid = Pid::from_raw(i32::try_from(child.id()).unwrap()).unwrap();
    rustix::process::kill_process(pid, Signal::TERM).ok();
}

fn kill_if_running(child: &mut Child) {
    child.kill().ok();
    child.wait().ok();
}

pub fn remove_dir_if_present(dir: &Path) {
    fs::remove_dir_all(dir).ok();
}

pub struct TempFolder(PathBuf);

impl TempFolder {
    #[must_use]
    pub fn new(name: &str) -> TempFolder {
        let path = env::temp_dir().join(format!("mars-core-{name}-{}", process::id()));
        remove_dir_if_present(&path);
        fs::create_dir_all(&path).unwrap();
        TempFolder(path)
    }
}

impl Deref for TempFolder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        remove_dir_if_present(&self.0);
    }
}

pub fn next(client: &mut Client, within: Duration) -> Msg {
    client
        .recv_timeout(within)
        .expect("reads")
        .expect("a message in time")
}

#[track_caller]
pub fn until(client: &mut Client, within: Duration, mut wanted: impl FnMut(&Msg) -> bool) -> Msg {
    let deadline = Instant::now() + within;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "nothing matched in {within:?}");
        if let Some(msg) = client.recv_timeout(left).expect("reads")
            && wanted(&msg)
        {
            return msg;
        }
    }
}

#[must_use]
pub fn scratch() -> PathBuf {
    let in_memory = Path::new(IN_MEMORY);
    if in_memory.is_dir() {
        in_memory.to_path_buf()
    } else {
        env::temp_dir()
    }
}

#[track_caller]
pub fn eventually(within: Duration, mut holds: impl FnMut() -> bool) {
    let deadline = Instant::now() + within;
    while !holds() {
        assert!(Instant::now() < deadline, "not true within {within:?}");
        thread::sleep(EVENTUALLY_POLL);
    }
}

fn subscribed(socket: &Path, topic: &str) -> Client {
    let mut client = Client::connect(socket, Role::Ctl).unwrap();
    client.sub(&[topic]).unwrap().unwrap();
    client
}

#[must_use]
pub fn snap(socket: &Path, topic: &str) -> serde_json::Value {
    let mut client = subscribed(socket, topic);
    let mut mirror = Mirror::new();
    let first = until(&mut client, LONG_WAIT, is_published_snap);
    let mut whole = mirror.apply(&first).expect("a snapshot always applies");
    while whole.is_none() {
        let part = until(&mut client, LONG_WAIT, |msg| {
            matches!(msg, FromCore::Rows { .. })
        });
        whole = mirror.apply(&part).expect("a snapshot's parts follow it");
    }
    mirror.get(topic).cloned().unwrap_or_default()
}

#[must_use]
pub fn published(socket: &Path, topic: &str) -> bool {
    let mut client = subscribed(socket, topic);
    let first = until(&mut client, LONG_WAIT, |msg| {
        matches!(msg, FromCore::Snap { .. })
    });
    is_published_snap(&first)
}

#[must_use]
pub fn is_published_snap(msg: &Msg) -> bool {
    matches!(msg, FromCore::Snap { ready, .. } if *ready != Some(false))
}

#[derive(Clone, Copy)]
pub enum BusKind {
    Session,
    System,
}

impl BusKind {
    fn name(self) -> &'static str {
        match self {
            BusKind::Session => "session",
            BusKind::System => "system",
        }
    }
}

pub const BUS_SERVICES: &str = "services";

pub struct Bus {
    pub dir: PathBuf,
    pub address: String,
    child: Child,
}

impl Bus {
    #[must_use]
    pub fn start(kind: BusKind) -> Bus {
        static NEXT_BUS: AtomicU32 = AtomicU32::new(0);
        let number = NEXT_BUS.fetch_add(1, Ordering::Relaxed);
        let dir = scratch().join(format!("mars-core-bus-{}-{number}", process::id()));
        remove_dir_if_present(&dir);
        let services = dir.join(BUS_SERVICES);
        fs::create_dir_all(&services).unwrap();
        let socket = dir.join("bus");
        let conf = dir.join("bus.conf");
        fs::write(
            &conf,
            format!(
                r#"<busconfig><type>{}</type><listen>unix:path={}</listen><auth>EXTERNAL</auth><servicedir>{}</servicedir>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>"#,
                kind.name(),
                socket.display(),
                services.display()
            ),
        )
        .unwrap();
        let mut command = Command::new("dbus-daemon");
        command
            .arg(format!("--config-file={}", conf.display()))
            .args(["--nofork", "--nopidfile"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        die_with_parent(&mut command);
        let child = command.spawn().expect("dbus-daemon starts");
        eventually(STARTUP_LIMIT, || socket.exists());
        Bus {
            address: format!("unix:path={}", socket.display()),
            dir,
            child,
        }
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        kill_if_running(&mut self.child);
        remove_dir_if_present(&self.dir);
    }
}

pub fn die_with_parent(command: &mut Command) {
    // SAFETY: between fork and exec it only calls prctl, which is async-signal-safe.
    unsafe {
        command.pre_exec(|| {
            rustix::process::set_parent_process_death_signal(Some(Signal::TERM)).map_err(Into::into)
        });
    }
}

pub fn logging_script(dir: &Path, name: &str, body: &str) {
    script(dir, name, &format!("{}\n{body}", logs_call(dir, name)));
}

pub fn script_logging_when_done(dir: &Path, name: &str, body: &str) {
    script(dir, name, &format!("{body}\n{}\n", logs_call(dir, name)));
}

pub fn wl_copy_logging_its_text(dir: &Path) {
    let log = dir.join("calls");
    let text = format!(
        "text=$(/usr/bin/cat)\necho \"wl-copy $* $text\" >> {}\n",
        log.display()
    );
    script(dir, "wl-copy", &text);
}

fn logs_call(dir: &Path, name: &str) -> String {
    format!("echo \"{name} $*\" >> {}/calls", dir.display())
}

fn script(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{text}")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[must_use]
pub fn calls(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join("calls"))
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}
