use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::awake;
use super::awake::Awake;
use super::files;
use super::paths::Paths;
use super::paths::SEEN_FILE_NAME;
use super::paths::paths;
use super::popup::Popup;
use super::remotes::Effect;
use super::remotes::Remotes;
use super::session::Session;
use super::session::Status;
use crate::hub::Shown;
use crate::mailbox::Cmd;
use crate::module::Ctx;
use crate::modules::notify::Quieters;
use crate::util::desktop;
use crate::util::inotify::Event;
use crate::util::inotify::Inotify;
use crate::util::inotify::dir_changes;

const RESCAN_SETTLE: Duration = Duration::from_millis(40);
const STEP_SETTLE: Duration = Duration::from_millis(400);
const TIMES_REFRESH: Duration = Duration::from_secs(30);
const WATCH_RETRY: Duration = Duration::from_secs(30);
const VSCODE_FALLBACK_ICON: &str = "com.visualstudio.code";
const PANEL: &str = "claude";

pub(super) struct Watcher {
    pub(super) ctx: Ctx,
    pub(super) paths: Paths,
    pub(super) dir_watches: Inotify,
    pub(super) sessions_watch: Option<i32>,
    pub(super) seen_watch: Option<i32>,
    pub(super) awake: Awake,
    pub(super) awake_watch: Option<i32>,
    pub(super) transcript_watches: Inotify,
    pub(super) followed: HashMap<PathBuf, i32>,
    pub(super) exits_tx: UnboundedSender<i32>,
    pub(super) exits: UnboundedReceiver<i32>,
    pub(super) exit_waits: HashMap<i32, JoinHandle<()>>,
    pub(super) list: Vec<Session>,
    pub(super) last_status: HashMap<String, Status>,
    pub(super) seen: HashMap<String, f64>,
    pub(super) auto_seen: HashMap<String, f64>,
    pub(super) needed_you: u64,
    pub(super) questions: u64,
    pub(super) titles: files::Titles,
    pub(super) remotes: Remotes,
    pub(super) vscode_icons: Vec<String>,
    pub(super) shown: bool,
    pub(super) panel_open: bool,
    pub(super) popup: Popup,
    pub(super) rescan_at: Option<Instant>,
    pub(super) step_at: Option<Instant>,
}

impl Watcher {
    pub(super) fn new(ctx: Ctx, quieters: &Quieters) -> anyhow::Result<Watcher> {
        let (exits_tx, exits) = mpsc::unbounded_channel();
        let popup = Popup::default();
        quieters.register(ctx.id, Box::new(popup.quieter()));
        Ok(Watcher {
            paths: paths(),
            dir_watches: Inotify::new()?,
            sessions_watch: None,
            seen_watch: None,
            awake: Awake::new(awake::shell_runtime_dir(&ctx)),
            awake_watch: None,
            transcript_watches: Inotify::new()?,
            followed: HashMap::new(),
            exits_tx,
            exits,
            exit_waits: HashMap::new(),
            list: Vec::new(),
            last_status: HashMap::new(),
            seen: HashMap::new(),
            auto_seen: HashMap::new(),
            needed_you: 0,
            questions: 0,
            titles: files::Titles::default(),
            remotes: Remotes::new(&ctx),
            vscode_icons: vscode_icons(),
            shown: false,
            panel_open: false,
            popup,
            rescan_at: None,
            step_at: None,
            ctx,
        })
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let mut shown_rx = self.ctx.shown();
        self.shown = panel_or_tooltip_shown(&shown_rx.borrow());
        self.panel_open = shown_rx.borrow().contains(PANEL);
        self.watch_dirs();
        self.reload_seen().await;
        self.rescan().await;
        let mut times = tokio::time::interval_at(Instant::now() + TIMES_REFRESH, TIMES_REFRESH);
        let mut watch_retry = tokio::time::interval_at(Instant::now() + WATCH_RETRY, WATCH_RETRY);
        loop {
            let watching = self.sessions_watch.is_some() && self.awake_watch.is_some();
            tokio::select! {
                events = self.dir_watches.events() => self.dirs_changed(&events?).await,
                Some(_) = self.exits.recv() => self.rescan_soon(),
                () = sleep_until(self.rescan_at) => {
                    self.rescan_at = None;
                    self.rescan().await;
                }
                events = self.transcript_watches.events(), if !self.followed.is_empty() => {
                    events?;
                    self.step_at.get_or_insert(Instant::now() + STEP_SETTLE);
                }
                Some(message) = self.remotes.messages.recv() => {
                    let effect = self.remotes.apply(message);
                    self.remote_changed(&effect);
                }
                Some(event) = self.remotes.window_events.recv() => {
                    self.remotes.on_window_event(&event);
                }
                () = sleep_until(self.remotes.look_at) => {
                    let effect = self.remotes.look(&self.ctx).await;
                    self.remote_changed(&effect);
                }
                () = sleep_until(self.awake.grace_at) => self.grace_over(),
                () = sleep_until(self.awake.check_at) => self.awake.check_while_held(&self.ctx).await,
                () = sleep_until(self.step_at) => {
                    self.step_at = None;
                    self.publish().await;
                }
                _ = times.tick(), if self.shown => self.publish().await,
                _ = watch_retry.tick(), if !watching => {
                    self.watch_dirs();
                    if self.sessions_watch.is_some() {
                        self.rescan().await;
                    }
                }
                changed = shown_rx.changed() => {
                    changed?;
                    self.panel_shown(shown_rx.borrow().contains(PANEL));
                    let now_shown = panel_or_tooltip_shown(&shown_rx.borrow());
                    if now_shown != self.shown {
                        self.shown = now_shown;
                        times.reset();
                        self.publish().await;
                    }
                }
                cmd = self.ctx.cmd() => self.answer(cmd).await,
            }
        }
    }

    pub(super) fn panel_shown(&mut self, open: bool) {
        if open && !self.panel_open {
            self.popup.later();
            self.publish_popup();
        }
        self.panel_open = open;
    }

    pub(super) fn publish_popup(&self) {
        self.ctx.state("claude.popup", self.popup.topic(&self.list));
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

    pub(super) async fn dirs_changed(&mut self, events: &[Event]) {
        let mut seen_changed = false;
        let mut awake_changed = false;
        for event in events {
            let name = event.name_text();
            if Some(event.wd) == self.sessions_watch {
                self.rescan_soon();
            }
            if Some(event.wd) == self.seen_watch && name == Some(SEEN_FILE_NAME) {
                seen_changed = true;
            }
            if Some(event.wd) == self.awake_watch
                && matches!(
                    name,
                    Some(awake::SLEEP_DUE_FILE_NAME | awake::LID_AWAKE_FILE_NAME)
                )
            {
                awake_changed = true;
            }
        }
        if seen_changed {
            self.reload_seen().await;
        }
        if awake_changed {
            self.refresh_awake();
        }
        if seen_changed || awake_changed {
            self.publish().await;
        }
    }

    pub(super) async fn answer(&mut self, cmd: Cmd) {
        let reply = self.command(&cmd.verb, &cmd.args).await;
        cmd.reply.send(reply);
    }

    pub(super) fn create_missing_sessions_dir(&self) {
        if !self.paths.sessions.exists() && self.ctx.acting().is_ok() {
            fs::create_dir_all(&self.paths.sessions).ok();
        }
    }

    pub(super) fn watch_dirs(&mut self) {
        if self.sessions_watch.is_none() {
            self.create_missing_sessions_dir();
            self.sessions_watch = self
                .dir_watches
                .add(&self.paths.sessions, dir_changes())
                .ok();
        }
        if self.seen_watch.is_none()
            && let Some(dir) = self.paths.seen.parent()
        {
            self.seen_watch = self.dir_watches.add(dir, dir_changes()).ok();
        }
        if self.awake_watch.is_none() {
            self.awake_watch = self.dir_watches.add(&self.awake.dir, dir_changes()).ok();
        }
    }
}

pub(super) fn panel_or_tooltip_shown(shown: &Shown) -> bool {
    shown.contains(PANEL) || shown.contains("claude.tooltip")
}

pub(super) async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

pub(super) fn vscode_icons() -> Vec<String> {
    let ids = desktop::VSCODE_DESKTOP_IDS.map(String::from);
    let app = desktop::find(&ids, &desktop::data_dirs(), &desktop::languages());
    let mut icons: Vec<String> = app.and_then(|a| a.icon).into_iter().collect();
    if !icons.iter().any(|icon| icon == VSCODE_FALLBACK_ICON) {
        icons.push(VSCODE_FALLBACK_ICON.into());
    }
    icons
}
