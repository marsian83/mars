use std::collections::HashMap;
use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use jiff::tz::TimeZone;
use mars_ext::Core;
use mars_ext::Failure;
use mars_ext::util::inotify;
use mars_ext::util::inotify::Inotify;
use mars_ext::util::now_s;
use mars_ext::util::process_exit;
use mars_ext::util::send_if_listening;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::account;
use super::account::Permissions;
use super::app_chats;
use super::app_chats::AppChat;
use super::by_hand;
use super::folders::Folders;
use super::folders::InUse;
use super::standing::Facts;
use super::standing::Server;
use super::standing::Standing;
use super::standing::Step;
use super::units;
use super::units::Unit;
use super::units::Units;
use super::usage;
use super::usage::Usage;
use super::words;
use super::words::Row;
use crate::paths::Paths;
use crate::places::Places;
use crate::watcher::sleep_until;

const CLAUDE: &str = "claude";
const SYSTEMCTL: &str = "systemctl";
const SYSTEMD_RUN: &str = "systemd-run";
const REMOTE_TOPIC: &str = "remote_control";
const USAGE_TOPIC: &str = "usage";
const OPEN_TERMINAL: &str = "spawn.cmd";
const CREDENTIALS_FILE: &str = ".credentials.json";
const READ_CHATS: &str = "remote_chats";
const CALLS: [&str; 6] = [
    "remote_switch",
    "remote_trust",
    "remote_allow",
    READ_CHATS,
    "remote_resume",
    "sign_in",
];
const SETTLES_IN: Duration = Duration::from_secs(2);
const LOGIN_SETTLES_IN: Duration = Duration::from_millis(500);
const USAGE_FRESH_FOR_S: f64 = 60.0;
const USAGE_FRESH_FOR_THE_BAR_S: f64 = 300.0;

pub(crate) enum Heard {
    InUse(Vec<InUse>),
    Shown(bool),
    Online(bool),
    TurnEnded,
    Call { id: u64, op: String, args: Value },
}

pub(crate) struct ClaudeCode {
    desk: UnboundedSender<Heard>,
    task: JoinHandle<()>,
}

impl ClaudeCode {
    pub(crate) fn start(core: Core, places: &Places) -> io::Result<ClaudeCode> {
        let (desk, heard) = mpsc::unbounded_channel();
        let at_work = Desk::new(core, places)?;
        let task = tokio::spawn(at_work.run(heard));
        Ok(ClaudeCode { desk, task })
    }

    #[must_use]
    pub(crate) fn answers(op: &str) -> bool {
        CALLS.contains(&op)
    }

    pub(crate) fn tell(&self, heard: Heard) {
        send_if_listening(&self.desk, heard);
    }
}

impl Drop for ClaudeCode {
    fn drop(&mut self) {
        self.task.abort();
    }
}

enum Told {
    SignedIn(Option<bool>),
    Usage(io::Result<Usage>),
    Chats { call: u64, chats: Vec<AppChat> },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Question {
    Login,
    Usage,
}

struct Answered {
    usage: Usage,
    at: f64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Waiting {
    KeepsItsPace,
    TriesNow,
}

struct Desk {
    core: Core,
    program_dirs: Vec<PathBuf>,
    home: PathBuf,
    state: PathBuf,
    projects: PathBuf,
    claude_json: PathBuf,
    folders: Folders,
    permissions: Permissions,
    signed_in: Option<bool>,
    online: bool,
    shown: bool,
    from_afar: HashMap<PathBuf, usize>,
    run_by_hand: HashMap<u32, PathBuf>,
    rows: Vec<Row>,
    usage: Option<Answered>,
    open_questions: HashSet<Question>,
    asked: JoinSet<Told>,
    login_watch: Inotify,
    exits_tx: UnboundedSender<u32>,
    exits: UnboundedReceiver<u32>,
    exit_waits: HashMap<u32, JoinHandle<()>>,
    look_at: Option<Instant>,
    login_at: Option<Instant>,
}

impl Desk {
    fn new(core: Core, places: &Places) -> io::Result<Desk> {
        let (exits_tx, exits) = mpsc::unbounded_channel();
        let login_watch = Inotify::new()?;
        if let Err(error) = login_watch.add(&places.claude_config, inotify::dir_changes()) {
            log::warn!("{}: {error}", places.claude_config.display());
        }
        Ok(Desk {
            core,
            program_dirs: places.program_dirs.clone(),
            home: places.home.clone(),
            state: places.state.clone(),
            projects: Paths::of(places).projects,
            claude_json: places.claude_json.clone(),
            folders: Folders::read(
                places.remote_folders.clone(),
                places.home.clone(),
                [places.claude_config.clone(), places.runtime.clone()],
            ),
            permissions: Permissions::default(),
            signed_in: None,
            online: true,
            shown: false,
            from_afar: HashMap::new(),
            run_by_hand: HashMap::new(),
            rows: Vec::new(),
            usage: None,
            open_questions: HashSet::new(),
            asked: JoinSet::new(),
            login_watch,
            exits_tx,
            exits,
            exit_waits: HashMap::new(),
            look_at: None,
            login_at: None,
        })
    }

    async fn run(mut self, mut heard: UnboundedReceiver<Heard>) {
        self.publish_usage();
        self.ask_login();
        loop {
            let usage_reset = self.usage_reset();
            tokio::select! {
                told = heard.recv() => match told {
                    Some(told) => self.took(told).await,
                    None => return,
                },
                Some(answer) = self.asked.join_next(), if !self.asked.is_empty() => {
                    if let Ok(answer) = answer {
                        self.told(answer).await;
                    }
                }
                changes = self.login_watch.events() => match changes {
                    Ok(changes) => self.config_changed(&changes),
                    Err(error) => {
                        log::error!("following Claude's sign-in: {error}");
                        return;
                    }
                },
                Some(pid) = self.exits.recv() => {
                    self.exit_waits.remove(&pid);
                    self.run_by_hand.remove(&pid);
                    self.look(Waiting::KeepsItsPace).await;
                }
                () = sleep_until(self.login_at) => {
                    self.login_at = None;
                    self.ask_login();
                }
                () = sleep_until(self.look_at) => self.look(Waiting::KeepsItsPace).await,
                () = sleep_until(usage_reset) => {
                    self.publish_usage();
                    self.ask_usage(0.0);
                }
            }
        }
    }

    async fn took(&mut self, heard: Heard) {
        match heard {
            Heard::InUse(in_use) => self.used(in_use).await,
            Heard::Shown(shown) => {
                let opened = shown && !self.shown;
                self.shown = shown;
                if opened {
                    self.publish_usage();
                    self.look(Waiting::TriesNow).await;
                    self.ask_login();
                    self.ask_usage(USAGE_FRESH_FOR_S);
                }
            }
            Heard::Online(online) => {
                let came_back = online && !self.online;
                let changed = online != self.online;
                self.online = online;
                if changed {
                    self.publish_usage();
                    let waiting = if came_back {
                        Waiting::TriesNow
                    } else {
                        Waiting::KeepsItsPace
                    };
                    self.look(waiting).await;
                }
            }
            Heard::TurnEnded => self.ask_usage(USAGE_FRESH_FOR_THE_BAR_S),
            Heard::Call { id, op, args } if op == READ_CHATS => self.read_chats(id, &args),
            Heard::Call { id, op, args } => {
                let reply = self.command(&op, &args).await;
                self.core.reply(id, reply);
            }
        }
    }

    async fn told(&mut self, answer: Told) {
        match answer {
            Told::SignedIn(signed_in) => {
                self.open_questions.remove(&Question::Login);
                let signed_in_again = self.signed_in == Some(false) && signed_in == Some(true);
                self.signed_in = signed_in;
                let waiting = if signed_in_again {
                    Waiting::TriesNow
                } else {
                    Waiting::KeepsItsPace
                };
                self.publish_usage();
                self.look(waiting).await;
                if signed_in_again || self.usage.is_none() {
                    self.ask_usage(0.0);
                }
            }
            Told::Usage(usage) => {
                self.open_questions.remove(&Question::Usage);
                match usage {
                    Ok(usage) => {
                        let at = now_s();
                        self.usage = Some(Answered { usage, at });
                    }
                    Err(error) => log::warn!("asking Claude Code for its usage: {error}"),
                }
                self.publish_usage();
            }
            Told::Chats { call, chats } => {
                let rows = app_chats::rows(&chats, now_s());
                self.core.reply(call, Ok(json!({ "chats": rows })));
            }
        }
    }

    fn read_chats(&mut self, call: u64, args: &Value) {
        match self.folder_in(args) {
            Ok(folder) => {
                let projects = self.projects.clone();
                self.asked.spawn_blocking(move || Told::Chats {
                    call,
                    chats: app_chats::latest_in(&folder, &projects),
                });
            }
            Err(failure) => self.core.reply(call, Err(failure)),
        }
    }

    async fn used(&mut self, in_use: Vec<InUse>) {
        let now = now_s();
        let mut changed = false;
        for used in &in_use {
            changed |= self.folders.used(&used.folder, now);
        }
        self.from_afar = in_use
            .into_iter()
            .map(|used| (used.folder, used.from_afar))
            .collect();
        if changed {
            self.write_folders();
        }
        if changed || self.shown {
            self.look(Waiting::KeepsItsPace).await;
        }
    }

    fn write_folders(&self) {
        if let Err(error) = self.folders.write() {
            log::warn!("writing the Remote Control folders: {error}");
        }
    }

    fn config_changed(&mut self, changes: &[inotify::Event]) {
        let login_changed = changes
            .iter()
            .any(|change| change.name_text() == Some(CREDENTIALS_FILE));
        if login_changed {
            self.login_at
                .get_or_insert(Instant::now() + LOGIN_SETTLES_IN);
        }
    }

    fn program(&self, name: &str) -> Option<PathBuf> {
        self.program_dirs
            .iter()
            .map(|folder| folder.join(name))
            .find(|program| program.is_file())
    }

    fn ask_login(&mut self) {
        if self.open_questions.contains(&Question::Login) {
            return;
        }
        let Some(claude) = self.program(CLAUDE) else {
            self.publish_not_installed();
            return;
        };
        self.open_questions.insert(Question::Login);
        self.asked
            .spawn(async move { Told::SignedIn(account::signed_in(&claude).await) });
    }

    fn ask_usage(&mut self, fresh_for_s: f64) {
        let fresh = (self.usage.as_ref()).is_some_and(|known| now_s() - known.at < fresh_for_s);
        let asked = self.open_questions.contains(&Question::Usage);
        if fresh || asked || !self.online || self.signed_in != Some(true) {
            return;
        }
        let Some(claude) = self.program(CLAUDE) else {
            return;
        };
        let from = self.state.clone();
        self.open_questions.insert(Question::Usage);
        self.asked
            .spawn(async move { Told::Usage(usage::asked_of(&claude, &from).await) });
    }

    fn usage_reset(&self) -> Option<Instant> {
        let known = self.usage.as_ref()?;
        let left = known.usage.next_reset(known.at)? - now_s();
        let left = Duration::try_from_secs_f64(left).ok()?;
        Some(Instant::now() + left)
    }

    fn publish_not_installed(&self) {
        self.core
            .publish(REMOTE_TOPIC, json!({ "installed": false }));
    }

    fn publish_usage(&self) {
        let topic = if self.signed_in == Some(false) {
            json!({"signed_out": true, "sub": "Sign in to see it", "tone": "attention",
                "limits": [], "note": ""})
        } else if let Some(known) = &self.usage {
            let (now, zone) = (now_s(), TimeZone::system());
            known.usage.topic(now, now - known.at, self.online, &zone)
        } else {
            let sub = if self.online {
                "Checking"
            } else {
                "Waiting for internet"
            };
            json!({"sub": sub, "tone": "", "limits": [], "note": sub})
        };
        self.core.publish(USAGE_TOPIC, topic);
    }

    fn programs(&self) -> Option<(PathBuf, Units)> {
        let units = Units::new(self.program(SYSTEMCTL)?, self.program(SYSTEMD_RUN)?);
        Some((self.program(CLAUDE)?, units))
    }

    async fn read_processes_and_permissions(&mut self) -> Option<Vec<u32>> {
        let claude_json = self.claude_json.clone();
        let read = tokio::task::spawn_blocking(move || {
            let permissions = Permissions::read(&claude_json);
            (by_hand::servers_run_by_hand(), permissions)
        });
        let (servers, permissions) = read.await.ok()?;
        if let Some(permissions) = permissions {
            self.permissions = permissions;
        }
        Some(servers)
    }

    async fn find_folders_run_by_hand(&mut self, units: &Units, servers: &[u32]) {
        self.run_by_hand.retain(|pid, _| servers.contains(pid));
        for pid in servers {
            if self.run_by_hand.contains_key(pid) {
                continue;
            }
            match units.folder_of(*pid).await {
                Ok(folder) => {
                    self.run_by_hand.insert(*pid, folder);
                }
                Err(error) => log::warn!("the folder of claude rc (pid {pid}): {error}"),
            }
        }
    }

    async fn look(&mut self, waiting: Waiting) {
        self.look_at = None;
        let Some((claude, units)) = self.programs() else {
            self.publish_not_installed();
            return;
        };
        let Some(servers) = self.read_processes_and_permissions().await else {
            return;
        };
        self.find_folders_run_by_hand(&units, &servers).await;
        self.join_folders_run_by_hand();
        let listed_units = match units.list().await {
            Ok(units) => units,
            Err(error) => {
                log::warn!("listing the Remote Control servers: {error}");
                return;
            }
        };
        let listed = self.folders.listed(now_s());
        self.stop_servers_without_a_folder(&units, &listed_units, &listed)
            .await;
        let mut rows = Vec::new();
        for (folder, on) in listed {
            let unit = units::unit_of(&folder);
            let facts = Facts {
                on,
                run_by_hand: self.run_by_hand.values().any(|served| *served == folder),
                signed_in: self.signed_in != Some(false),
                allowed: self.permissions.allows_remote_control,
                trusted: self.permissions.trusts(&folder),
                online: self.online,
                server: server_named(&unit, &listed_units),
            };
            let trying_again = facts.standing() == Standing::TryingAgain;
            let done = match facts.step() {
                Some(Step::Start) => units.start(&claude, &folder).await,
                Some(Step::Stop) => units.stop(&unit).await,
                None if trying_again && waiting == Waiting::TriesNow => units.try_now(&unit).await,
                None => Ok(()),
            };
            if let Err(error) = done {
                log::warn!("Remote Control in {}: {error}", folder.display());
            }
            rows.push(Row {
                on,
                standing: facts.standing(),
                from_afar: self.from_afar.get(&folder).copied().unwrap_or(0),
                folder,
            });
        }
        self.wait_for_exits(&servers);
        self.show(rows);
    }

    fn show(&mut self, rows: Vec<Row>) {
        let settling = rows
            .iter()
            .any(|row| matches!(row.standing, Standing::Starting | Standing::TryingAgain));
        if settling && self.shown {
            self.look_at = Some(Instant::now() + SETTLES_IN);
        }
        self.rows = rows;
        self.core
            .publish(REMOTE_TOPIC, words::topic(&self.rows, &self.home));
    }

    fn join_folders_run_by_hand(&mut self) {
        let now = now_s();
        let mut changed = false;
        for folder in self.run_by_hand.values() {
            changed |= self.folders.used(folder, now);
        }
        if changed {
            self.write_folders();
        }
    }

    async fn stop_servers_without_a_folder(
        &self,
        units: &Units,
        listed_units: &[Unit],
        listed: &[(PathBuf, bool)],
    ) {
        for unit in listed_units {
            let kept = listed
                .iter()
                .any(|(folder, _)| units::unit_of(folder) == unit.name);
            if !kept && let Err(error) = units.stop(&unit.name).await {
                log::warn!("stopping {}: {error}", unit.name);
            }
        }
    }

    fn wait_for_exits(&mut self, servers: &[u32]) {
        for &pid in servers {
            if self.exit_waits.contains_key(&pid) {
                continue;
            }
            let Ok(exit) = process_exit(pid) else {
                continue;
            };
            let exits = self.exits_tx.clone();
            let wait = tokio::spawn(async move {
                if exit.readable().await.is_ok() {
                    send_if_listening(&exits, pid);
                }
            });
            self.exit_waits.insert(pid, wait);
        }
    }

    async fn command(&mut self, op: &str, args: &Value) -> Result<Value, Failure> {
        match op {
            "remote_switch" => {
                let folder = self.folder_in(args)?;
                let on = args["on"]
                    .as_bool()
                    .ok_or_else(|| Failure::new("bad_request", "on: true or false"))?;
                self.folders
                    .switch(&folder, on)
                    .map_err(|error| Failure::new("failed", format!("not saved: {error}")))?;
                self.look(Waiting::TriesNow).await;
                Ok(json!({}))
            }
            "remote_trust" => {
                let folder = self.folder_in(args)?;
                self.in_a_terminal(&[CLAUDE], &folder).await
            }
            "remote_allow" => {
                let folder = self.folder_to_allow_from();
                self.in_a_terminal(&[CLAUDE, "remote-control"], &folder)
                    .await
            }
            "remote_resume" => {
                let folder = self.folder_in(args)?;
                let id = args["id"]
                    .as_str()
                    .filter(|id| is_chat_id(id))
                    .ok_or_else(|| Failure::new("bad_request", "id: a saved chat's id"))?;
                self.in_a_terminal(&[CLAUDE, "--resume", id], &folder).await
            }
            "sign_in" => {
                let home = self.home.clone();
                self.in_a_terminal(&[CLAUDE, "auth", "login"], &home).await
            }
            _ => Err(Failure::new("unknown", format!("no command {op}"))),
        }
    }

    fn folder_in(&self, args: &Value) -> Result<PathBuf, Failure> {
        let folder = args["folder"].as_str().map(PathBuf::from);
        folder
            .filter(|folder| self.folders.has(folder))
            .ok_or_else(|| Failure::new("bad_request", "folder: one the panel lists"))
    }

    fn folder_to_allow_from(&self) -> PathBuf {
        self.rows
            .iter()
            .map(|row| &row.folder)
            .find(|folder| self.permissions.trusts(folder))
            .or_else(|| self.rows.first().map(|row| &row.folder))
            .unwrap_or(&self.home)
            .clone()
    }

    async fn in_a_terminal(&self, argv: &[&str], folder: &Path) -> Result<Value, Failure> {
        let args = json!({"argv": argv, "terminal": true, "folder": folder.to_string_lossy()});
        self.core.call(OPEN_TERMINAL, args).await
    }
}

fn is_chat_id(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn server_named(name: &str, listed: &[Unit]) -> Server {
    match listed.iter().find(|unit| unit.name == name) {
        None => Server::Missing,
        Some(unit) if unit.running => Server::Running,
        Some(_) => Server::BetweenTries,
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        for wait in self.exit_waits.values() {
            wait.abort();
        }
    }
}
