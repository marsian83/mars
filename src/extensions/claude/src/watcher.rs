use std::collections::HashMap;
use std::collections::HashSet;
use std::fs;
use std::future;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use mars_ext::Answer;
use mars_ext::Core;
use mars_ext::Event;
use mars_ext::Events;
use mars_ext::util::inotify;
use mars_ext::util::inotify::Happened;
use mars_ext::util::inotify::Inotify;
use mars_ext::util::inotify::Watch;
use mars_ext::util::inotify::dir_changes;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;
use tokio::time;
use tokio::time::Instant;
use tokio::time::Interval;

use super::awake::{Awake, LID_TOPIC};
use super::claude_code::ClaudeCode;
use super::claude_code::Heard;
use super::core_topics::CoreTopics;
use super::files;
use super::jump::ACTIVE_TOPIC;
use super::jump::CLIENTS_TOPIC;
use super::looking::SESSION_TOPIC;
use super::paths::Paths;
use super::places::Places;
use super::popup::Incoming;
use super::popup::KnownKinds;
use super::popup::Popup;
use super::remotes::Effect;
use super::remotes::Remotes;
use super::session::Session;
use super::session::Status;
use crate::util::desktop;

const RESCAN_SETTLE: Duration = Duration::from_millis(40);
pub(super) const STEP_SETTLE: Duration = Duration::from_millis(400);
const TIMES_REFRESH: Duration = Duration::from_secs(30);
const WATCH_RETRY: Duration = Duration::from_secs(30);
const VSCODE_DESKTOP_IDS: [&str; 4] = [
    "com.microsoft.VSCode.desktop",
    "code.desktop",
    "code-oss.desktop",
    "visual-studio-code.desktop",
];
const VSCODE_FALLBACK_ICON: &str = "com.visualstudio.code";
const PANEL: &str = "ext.claude.panel";
const TOOLTIP: &str = "ext.claude.tooltip";
const INTERNET_TOPIC: &str = "internet";
const REGION_TOPIC: &str = "region";
const NOTIFY_INCOMING: &str = "notify.incoming";
const CREDENTIALS_FILE: &str = ".credentials.json";

#[derive(Clone, Copy)]
struct SessionsWatch {
    config: i32,
    sessions: i32,
}

pub(super) struct Watcher {
    pub(super) core: Core,
    pub(super) paths: Paths,
    pub(super) core_topics: CoreTopics,
    pub(super) dir_watches: Inotify,
    sessions_watch: Option<SessionsWatch>,
    watch_retry: Interval,
    pub(super) awake: Awake,
    pub(super) claude_code: ClaudeCode,
    pub(super) transcript_watches: Inotify,
    pub(super) followed: HashMap<PathBuf, i32>,
    pub(super) exits_tx: UnboundedSender<i32>,
    pub(super) exits: UnboundedReceiver<i32>,
    pub(super) exit_waits: HashMap<i32, JoinHandle<()>>,
    pub(super) list: Vec<Session>,
    pub(super) last_status: HashMap<String, Status>,
    pub(super) seen: HashMap<String, f64>,
    pub(super) own_menus: HashSet<String>,
    pub(super) needed_you: u64,
    pub(super) questions: u64,
    pub(super) titles: files::Titles,
    pub(super) last_tails: HashMap<String, files::Tail>,
    pub(super) chat_in_front: Option<String>,
    pub(super) looked_at_due: Option<Instant>,
    pub(super) looked_at: Option<String>,
    pub(super) title_in_front: Option<(Value, String)>,
    pub(super) remotes: Remotes,
    pub(super) vscode_icons: Vec<String>,
    pub(super) shown: bool,
    pub(super) panel_open: bool,
    pub(super) popup: Popup,
    popup_sent: Value,
    front: Option<JoinHandle<()>>,
    pub(super) times: Interval,
    pub(super) rescan_at: Option<Instant>,
    pub(super) step_at: Option<Instant>,
}

impl Watcher {
    pub(super) fn new(core: Core, places: &Places) -> anyhow::Result<Watcher> {
        let (exits_tx, exits) = mpsc::unbounded_channel();
        if let Err(error) = fs::create_dir_all(&places.state) {
            log::warn!("claude: {}: {error}", places.state.display());
        }
        let paths = Paths::of(places);
        Ok(Watcher {
            remotes: Remotes::new(paths.ssh_config.clone()),
            paths,
            core_topics: CoreTopics::default(),
            dir_watches: Inotify::new()?,
            sessions_watch: None,
            watch_retry: time::interval_at(Instant::now() + WATCH_RETRY, WATCH_RETRY),
            awake: Awake::new(places.state.clone(), core.clone()),
            claude_code: ClaudeCode::start(core.clone(), places),
            transcript_watches: Inotify::new()?,
            followed: HashMap::new(),
            exits_tx,
            exits,
            exit_waits: HashMap::new(),
            list: Vec::new(),
            last_status: HashMap::new(),
            seen: HashMap::new(),
            own_menus: HashSet::new(),
            needed_you: 0,
            questions: 0,
            titles: files::Titles::default(),
            last_tails: HashMap::new(),
            chat_in_front: None,
            looked_at_due: None,
            looked_at: None,
            title_in_front: None,
            vscode_icons: vscode_icons(places),
            shown: false,
            panel_open: false,
            popup: Popup::default(),
            popup_sent: Value::Null,
            front: None,
            times: time::interval_at(Instant::now() + TIMES_REFRESH, TIMES_REFRESH),
            rescan_at: None,
            step_at: None,
            core,
        })
    }

    pub(super) async fn run(mut self, events: Events) -> anyhow::Result<()> {
        let (front, mut events) =
            answering_hooks_at_once(events, self.core.clone(), self.popup.known_kinds());
        self.front = Some(front);
        self.first_scan().await;
        loop {
            let watching = self.sessions_watch.is_some();
            tokio::select! {
                event = events.recv() => match event {
                    Some(event) => self.took(event).await,
                    None => return Ok(()),
                },
                changes = self.dir_watches.events() => self.dirs_changed(&changes?),
                Some(_) = self.exits.recv() => self.rescan_soon(),
                () = sleep_until(self.rescan_at) => {
                    self.rescan_at = None;
                    self.rescan().await;
                }
                changes = self.transcript_watches.events(), if !self.followed.is_empty() => {
                    changes?;
                    self.step_at.get_or_insert(Instant::now() + STEP_SETTLE);
                }
                Some(message) = self.remotes.messages.recv() => {
                    let effect = self.remotes.apply(message);
                    self.remote_changed(&effect);
                }
                () = sleep_until(self.step_at) => {
                    self.step_at = None;
                    self.publish().await;
                }
                () = sleep_until(self.looked_at_due) => {
                    self.looked_at_due = None;
                    self.looked_long_enough().await;
                }
                _ = self.times.tick(), if self.shown => self.publish().await,
                _ = self.watch_retry.tick(), if !watching => {
                    self.watch_dirs();
                    if self.sessions_watch.is_some() {
                        self.claude_code.tell(Heard::LoginChanged);
                        self.rescan().await;
                    }
                }
            }
        }
    }

    async fn took(&mut self, event: Event) {
        match event {
            Event::Call { id, op, args } if ClaudeCode::answers(&op) => {
                self.claude_code.tell(Heard::Call { id, op, args });
            }
            Event::Call { id, op, args } => {
                let reply = self.command(&op, &args).await;
                self.core.reply(id, reply);
            }
            Event::Hook { id, hook, event } => {
                let answer = hook_answer(&self.popup.known_kinds(), &hook, &event);
                self.core.answer(id, answer);
            }
            Event::Shown(surfaces) => self.shown_changed(&surfaces).await,
            Event::Topic { topic, value } => self.topic_changed(topic, value).await,
        }
    }

    async fn shown_changed(&mut self, surfaces: &[String]) {
        let showing = |surface: &str| surfaces.iter().any(|shown| shown == surface);
        self.panel_shown(showing(PANEL));
        let now_shown = showing(PANEL) || showing(TOOLTIP);
        if now_shown != self.shown {
            self.shown = now_shown;
            self.times.reset();
            self.publish().await;
        }
    }

    async fn topic_changed(&mut self, topic: String, value: Value) {
        let windows = topic == CLIENTS_TOPIC;
        let lid = topic == LID_TOPIC;
        let in_view = topic == ACTIVE_TOPIC || topic == SESSION_TOPIC;
        if topic == INTERNET_TOPIC {
            self.claude_code
                .tell(Heard::Online(value["online"] != false));
        }
        if topic == REGION_TOPIC {
            self.claude_code
                .tell(Heard::Hours24(value["hours24"] != false));
        }
        self.core_topics.set(topic, value);
        if windows {
            self.windows_changed();
        }
        if lid {
            self.lid_changed().await;
        }
        if in_view {
            self.look();
        }
    }

    async fn first_scan(&mut self) {
        self.watch_dirs();
        self.reload_seen().await;
        self.rescan().await;
    }

    fn windows_changed(&mut self) {
        let clients = self.core_topics.get(CLIENTS_TOPIC).unwrap_or(&Value::Null);
        let effect = self.remotes.look(clients);
        self.remote_changed(&effect);
    }

    pub(super) fn panel_shown(&mut self, open: bool) {
        if open == self.panel_open {
            return;
        }
        self.panel_open = open;
        self.claude_code.tell(Heard::Shown(open));
        if open {
            self.notice_asks();
        }
    }

    pub(super) fn publish_popup(&mut self) {
        let popup = self.popup.topic(&self.list);
        if popup != self.popup_sent {
            self.core.publish("popup", popup.clone());
            self.popup_sent = popup;
        }
    }

    pub(super) fn rescan_soon(&mut self) {
        self.rescan_at.get_or_insert(Instant::now() + RESCAN_SETTLE);
    }

    pub(super) fn remote_changed(&mut self, effect: &Effect) {
        match effect {
            Effect::Nothing => {}
            Effect::SessionsChanged => self.rescan_soon(),
            Effect::TailChanged => {
                if self.shown {
                    self.step_at.get_or_insert(Instant::now() + STEP_SETTLE);
                }
            }
        }
    }

    fn dirs_changed(&mut self, changes: &[inotify::Event]) {
        let Some(watch) = self.sessions_watch else {
            return;
        };
        let gone = changes.iter().any(|change| {
            (change.wd == watch.config || change.wd == watch.sessions)
                && change
                    .flags
                    .intersects(Happened::MOVE_SELF | Happened::IGNORED)
        });
        if gone {
            self.dir_watches.remove(watch.config);
            self.dir_watches.remove(watch.sessions);
            self.sessions_watch = self.watch_sessions().ok();
            self.watch_retry.reset();
        }
        if gone || changes.iter().any(|change| change.wd == watch.sessions) {
            self.rescan_soon();
        }
        let login_changed = changes.iter().any(|change| {
            change.wd == watch.config && change.name_text() == Some(CREDENTIALS_FILE)
        });
        if gone || login_changed {
            self.claude_code.tell(Heard::LoginChanged);
        }
    }

    fn watch_dirs(&mut self) {
        if self.sessions_watch.is_none() {
            if !self.paths.sessions.exists() {
                fs::create_dir_all(&self.paths.sessions).ok();
            }
            self.sessions_watch = self.watch_sessions().ok();
        }
    }

    fn watch_sessions(&self) -> io::Result<SessionsWatch> {
        let followed = dir_changes() | Watch::MOVE_SELF;
        Ok(SessionsWatch {
            config: self.dir_watches.add(&self.paths.config, followed)?,
            sessions: self.dir_watches.add(&self.paths.sessions, followed)?,
        })
    }
}

pub(super) async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => time::sleep_until(at).await,
        None => future::pending().await,
    }
}

fn vscode_icons(places: &Places) -> Vec<String> {
    let mut icons: Vec<String> =
        desktop::icon_of(&VSCODE_DESKTOP_IDS, &places.data_dirs, &places.program_dirs)
            .into_iter()
            .collect();
    if !icons.iter().any(|icon| icon == VSCODE_FALLBACK_ICON) {
        icons.push(VSCODE_FALLBACK_ICON.into());
    }
    icons
}

fn hook_answer(known_kinds: &KnownKinds, hook: &str, event: &Value) -> Answer {
    if hook == NOTIFY_INCOMING {
        known_kinds.answer_to(&Incoming::of(event))
    } else {
        Answer::Pass
    }
}

fn answering_hooks_at_once(
    mut events: Events,
    core: Core,
    known_kinds: KnownKinds,
) -> (JoinHandle<()>, UnboundedReceiver<Event>) {
    let (to_watcher, rest) = mpsc::unbounded_channel();
    let front = tokio::spawn(async move {
        while let Some(event) = events.next().await {
            match event {
                Event::Hook { id, hook, event } => {
                    core.answer(id, hook_answer(&known_kinds, &hook, &event));
                }
                other => {
                    if to_watcher.send(other).is_err() {
                        return;
                    }
                }
            }
        }
    });
    (front, rest)
}

impl Drop for Watcher {
    fn drop(&mut self) {
        for wait in self.exit_waits.values() {
            wait.abort();
        }
        if let Some(front) = &self.front {
            front.abort();
        }
    }
}
