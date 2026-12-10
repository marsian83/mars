use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;
use tokio::io::BufReader;
use tokio::net::UnixStream;
use tokio::task;
use tokio::time::Instant;

use super::arrival;
use super::device_places::DeviceKey;
use super::files;
use super::identity::{self, Connected, ScreenId};
use super::layout::Layout;
use super::layout_file::{self, Remembered};
use super::machine;
use super::monitors_lua;
use super::observed::observed;
use super::output::{self, Output};
use super::pointers::{Bluetooth, Display, Face, KnownScreen, PlaceRows, Pointer};
use super::rules::{Lid, Purpose, WorkspaceOwners, rules_for};
use super::smooth_at_login::SmoothAtLogin;
use super::things::{self, Shown};
use super::trial::Trial;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::hypr::socket;
use crate::util::atomic_file::written_if_changed;
use crate::util::system_root;

const SETTLE: Duration = Duration::from_secs(1);
const RECONNECT_AFTER: Duration = Duration::from_secs(2);
const EVAL_TIMEOUT: Duration = Duration::from_secs(8);
const EVENT_BUFFER_BYTES: usize = 16 * 1024;
const SMOOTH_FILE: &str = "arrangement-smooth";
const TRYING_MARKER: &str = "arrangement-trying";
const BROKEN_SUFFIX: &str = "broken";
const EXTEND_ANSWER: &str = "extend:";
pub(super) const MIRROR_ANSWER: &str = "mirror:";
const MONITOR_EVENTS: [&str; 5] = [
    "monitoradded",
    "monitoraddedv2",
    "monitorremoved",
    "monitorremovedv2",
    "configreloaded",
];

pub(super) type Events = BufReader<UnixStream>;

pub(super) enum NotApplied {
    WouldGoDark,
    Failed(String),
}

impl From<NotApplied> for CmdError {
    fn from(not_applied: NotApplied) -> CmdError {
        match not_applied {
            NotApplied::WouldGoDark => {
                CmdError::new("last_screen", "Another screen has to stay on".into())
            }
            NotApplied::Failed(text) => CmdError::new("failed", text),
        }
    }
}

pub(super) struct Arranging {
    pub ctx: Ctx,
    root: PathBuf,
    smooth_file: PathBuf,
    trying_marker: PathBuf,
    monitors_lua_unreadable: bool,
    pub remembered: Option<Remembered>,
    pub connected: Connected,
    pub saved: Layout,
    pub trial: Option<Trial>,
    pub smooth: SmoothAtLogin,
    lid: Lid,
    workspaces_in_effect: Option<WorkspaceOwners>,
    pub settle_at: Option<Instant>,
    pub reconnect_at: Option<Instant>,
    pub pointers: Vec<Pointer>,
    pub displays: Vec<Display>,
    pub faces: Vec<Face>,
    pub bluetooth_audio: Vec<DeviceKey>,
    pub pointer_shared: Option<Vec<DeviceKey>>,
    pub known_screens: Vec<KnownScreen>,
    pub pair_asked: Vec<(DeviceKey, Bluetooth)>,
    pub place_rows: PlaceRows,
}

pub(super) fn failed(error: &dyn std::fmt::Display) -> CmdError {
    CmdError::new("failed", error.to_string())
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, CmdError> {
    task::spawn_blocking(work)
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?
        .map_err(|error| failed(&error))
}

fn kept_aside(path: &Path, acting: bool) {
    let aside = path.with_extension(format!("toml.{BROKEN_SUFFIX}"));
    if acting && let Err(error) = fs::rename(path, &aside) {
        log::warn!("arrangement: keeping {} aside: {error}", path.display());
    }
}

fn read_remembered(acting: bool) -> Option<Remembered> {
    let path = files::layout_path();
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            log::warn!("arrangement: {}: {error}", path.display());
            kept_aside(&path, acting);
            return None;
        }
    };
    match layout_file::parsed(&text) {
        Ok(remembered) => Some(remembered),
        Err(error) => {
            log::warn!("arrangement: {}: {error}", path.display());
            kept_aside(&path, acting);
            None
        }
    }
}

fn login() -> String {
    env::var("HYPRLAND_INSTANCE_SIGNATURE").unwrap_or_default()
}

fn removed_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        Ok(()) | Err(_) => Ok(()),
    }
}

impl Arranging {
    pub(super) async fn start(ctx: Ctx, place_rows: PlaceRows) -> anyhow::Result<Arranging> {
        let acting = ctx.acting().is_ok();
        let smooth_file = ctx.opts.dir.join(SMOOTH_FILE);
        let trying_marker = ctx.opts.shell_runtime_dir().join(TRYING_MARKER);
        let (smooth_at, marker) = (smooth_file.clone(), trying_marker.clone());
        let (remembered, smooth) = task::spawn_blocking(move || {
            if acting && let Err(error) = removed_if_present(&marker) {
                log::warn!("arrangement: {}: {error}", marker.display());
            }
            let smooth_text = fs::read_to_string(smooth_at).unwrap_or_default();
            (
                read_remembered(acting),
                SmoothAtLogin::read(&smooth_text, &login()),
            )
        })
        .await?;
        Ok(Arranging {
            ctx,
            root: system_root(),
            smooth_file,
            trying_marker,
            monitors_lua_unreadable: false,
            remembered,
            connected: Connected::default(),
            saved: Layout::default(),
            trial: None,
            smooth,
            lid: Lid::Open,
            workspaces_in_effect: None,
            settle_at: Some(Instant::now()),
            reconnect_at: Some(Instant::now()),
            pointers: Vec::new(),
            displays: Vec::new(),
            faces: Vec::new(),
            bluetooth_audio: Vec::new(),
            pointer_shared: None,
            known_screens: Vec::new(),
            pair_asked: Vec::new(),
            place_rows,
        })
    }

    #[must_use]
    pub(super) fn in_effect(&self) -> &Layout {
        self.trial
            .as_ref()
            .map_or(&self.saved, |trial| &trial.tried)
    }

    pub(super) fn acting(&self) -> bool {
        self.ctx.acting().is_ok()
    }

    pub(super) fn publish(&self) {
        let placed = self.placed_devices();
        let choices = self
            .remembered
            .as_ref()
            .map(|remembered| remembered.choices)
            .unwrap_or_default();
        let shown = Shown {
            layout: self.in_effect(),
            connected: &self.connected,
            choices,
            mirroring: rules_for(self.in_effect(), Purpose::Now(self.lid)).mirroring(),
            seconds_left: self.trial.as_ref().map(|trial| trial.seconds_left),
            smooth: &self.smooth,
            devices: self.devices_json(&placed),
            paired: self.paired_json(),
        };
        self.ctx.state(things::TOPIC, things::state(&shown));
        self.send_places(&placed);
    }

    pub(super) async fn followed(&mut self) -> Option<Events> {
        self.reconnect_at = None;
        match socket::events().await {
            Ok(stream) => {
                self.settle_at = Some(Instant::now());
                Some(BufReader::with_capacity(EVENT_BUFFER_BYTES, stream))
            }
            Err(error) => {
                log::debug!("arrangement: Hyprland's events: {error}");
                self.reconnect_at = Some(Instant::now() + RECONNECT_AFTER);
                None
            }
        }
    }

    pub(super) fn events_ended(&mut self) {
        self.reconnect_at = Some(Instant::now() + RECONNECT_AFTER);
    }

    pub(super) fn heard(&mut self, line: &[u8]) {
        let name = line.split(|&byte| byte == b'>').next().unwrap_or_default();
        if MONITOR_EVENTS.iter().any(|event| event.as_bytes() == name) {
            self.settle_at = Some(Instant::now() + SETTLE);
        }
    }

    async fn read_screens(&mut self) -> Option<Connected> {
        let answer = match socket::query("monitors all").await {
            Ok(answer) => answer,
            Err(error) => {
                log::debug!("arrangement: Hyprland's monitors: {error}");
                self.settle_at = Some(Instant::now() + RECONNECT_AFTER);
                return None;
            }
        };
        let root = self.root.clone();
        let read = task::spawn_blocking(move || {
            let screens = machine::real_screens(&root, output::outputs_in(&answer));
            (screens, machine::lid(&root))
        })
        .await;
        match read {
            Ok((screens, lid)) => {
                self.lid = lid;
                Some(Connected::of(screens, self.in_effect()))
            }
            Err(error) => {
                log::warn!("arrangement: reading the screens: {error}");
                self.settle_at = Some(Instant::now() + RECONNECT_AFTER);
                None
            }
        }
    }

    pub(super) async fn look(&mut self) {
        self.settle_at = None;
        let Some(connected) = self.read_screens().await else {
            return;
        };
        let arrived = self.remembered.is_none() || connected.ports() != self.connected.ports();
        self.connected = connected;
        if arrived {
            self.arrived().await;
            self.devices_seen().await;
        }
        self.publish();
    }

    async fn arrived(&mut self) {
        if self.connected.is_empty() {
            return;
        }
        let mut remembered = match self.remembered.take() {
            Some(remembered) => remembered,
            None => self.imported().await,
        };
        let arrival = arrival::arrival(&mut remembered, &self.connected);
        remembered.keep(&self.connected.set_key(), &arrival.layout);
        let before = self.in_effect().clone();
        let before = if before.screens.is_empty() {
            remembered.latest_layout().cloned().unwrap_or_default()
        } else {
            before
        };
        self.remembered = Some(remembered);
        self.trial_ended();
        self.saved = arrival.layout;
        if !self.acting() {
            return;
        }
        let after = self.saved.clone();
        match self.applied(&before, &after).await {
            Ok(()) => {}
            Err(NotApplied::WouldGoDark) => {
                log::info!("arrangement: these screens would leave nothing lit; left as they are");
            }
            Err(NotApplied::Failed(text)) => {
                log::warn!("arrangement: applying the layout for these screens: {text}");
                self.shown_after_a_failure(&after, false).await;
            }
        }
        if let Err(error) = self.written().await {
            log::warn!("arrangement: saving the layout: {}", error.msg);
        }
        for id in arrival.to_ask_about {
            self.ask_about(&id);
        }
    }

    async fn imported(&mut self) -> Remembered {
        let path = files::monitors_path();
        let read = task::spawn_blocking(move || fs::read_to_string(path))
            .await
            .map_err(io::Error::other)
            .and_then(|read| read);
        let text = match read {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                log::warn!("arrangement: monitors.lua: {error}; it is left as it is");
                self.monitors_lua_unreadable = true;
                String::new()
            }
        };
        let imported = monitors_lua::imported(&text, &self.connected);
        let mut remembered = Remembered {
            waiting: imported.waiting,
            ..Remembered::default()
        };
        remembered.keep(&self.connected.set_key(), &imported.layout);
        remembered
    }

    async fn shown_now(&mut self) -> Vec<Output> {
        match self.read_screens().await {
            Some(connected) if connected.ports() == self.connected.ports() => {
                self.connected = connected;
            }
            Some(_) => self.settle_at = Some(Instant::now()),
            None => {}
        }
        self.connected
            .screens
            .iter()
            .map(|(_, output)| output.clone())
            .collect()
    }

    pub(super) async fn applied(
        &mut self,
        before: &Layout,
        after: &Layout,
    ) -> Result<(), NotApplied> {
        let outputs = self.shown_now().await;
        let purpose = Purpose::Now(self.lid);
        let rules = rules_for(after, purpose);
        if !rules.shows_a_picture() {
            return Err(NotApplied::WouldGoDark);
        }
        let owners_in_effect = self
            .workspaces_in_effect
            .get_or_insert_with(|| rules_for(before, purpose).workspaces);
        if let Some(code) = rules.eval_code(&outputs, owners_in_effect) {
            let answer = socket::eval_within(&code, EVAL_TIMEOUT)
                .await
                .map_err(|error| NotApplied::Failed(error.to_string()))?;
            if answer != "ok" {
                return Err(NotApplied::Failed(answer));
            }
            self.workspaces_in_effect = Some(rules.workspaces);
        }
        self.smooth.applied(before, after, purpose);
        let path = self.smooth_file.clone();
        let text = self.smooth.text();
        if let Err(error) = blocking(move || fs::write(path, text)).await {
            log::warn!("arrangement: {SMOOTH_FILE}: {}", error.msg);
        }
        Ok(())
    }

    pub(super) async fn shown_after_a_failure(&mut self, wanted: &Layout, tried: bool) {
        self.workspaces_in_effect = None;
        if let Some(connected) = self.read_screens().await {
            self.connected = connected;
        }
        let shown = observed(wanted, &self.connected, self.lid);
        if let Some(trial) = self.trial.as_mut() {
            trial.tried = shown;
        } else if tried || shown != self.saved {
            self.trial_began(shown);
        }
    }

    pub(super) fn trial_began(&mut self, tried: Layout) {
        self.trial = Some(Trial::started(tried));
        let marker = self.trying_marker.clone();
        let made = marker
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&marker, ""));
        if let Err(error) = made {
            log::warn!("arrangement: {}: {error}", marker.display());
        }
    }

    pub(super) fn trial_ended(&mut self) {
        if self.trial.take().is_none() {
            return;
        }
        if let Err(error) = removed_if_present(&self.trying_marker) {
            log::warn!("arrangement: {}: {error}", self.trying_marker.display());
        }
    }

    pub(super) async fn written(&mut self) -> Result<(), CmdError> {
        let set = self.connected.set_key();
        let Some(remembered) = self.remembered.as_mut() else {
            return Ok(());
        };
        remembered.keep(&set, &self.saved);
        let layout_text = layout_file::text_of(remembered);
        let monitors_text =
            (!self.monitors_lua_unreadable).then(|| monitors_lua::text_of(&self.saved));
        blocking(move || {
            written_if_changed(&files::layout_path(), &layout_text)?;
            if let Some(text) = monitors_text {
                written_if_changed(&files::monitors_path(), &text)?;
            }
            Ok(())
        })
        .await
    }

    fn ask_about(&self, id: &ScreenId) {
        let Some(output) = self.connected.output(id) else {
            return;
        };
        let name = identity::name_of(output);
        self.ctx.hub.tell(
            "notify",
            "notify.post",
            json!({
                "app": "Arrangement",
                "summary": format!("{name} is connected"),
                "body": "It extends the desktop. Mirror shows the main screen on it instead.",
                "icon": "video-display-symbolic",
                "key": format!("mars-arrangement-{id}"),
                "actions": [
                    [format!("{EXTEND_ANSWER}{id}"), "Extend"],
                    [format!("{MIRROR_ANSWER}{id}"), "Mirror"],
                ],
                "answer_to": "arrangement.answered",
            }),
        );
    }
}
