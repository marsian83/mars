use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Map, Value};

use super::{Power, user};
use crate::modules::wifi::hotspot_state_path;
use crate::util::inotify::{self, Event, Happened, Inotify};

const FAILED: &str = "failed";

pub(crate) struct StateFolder {
    folder: PathBuf,
    watch: Option<i32>,
}

impl StateFolder {
    pub(crate) fn follow(inotify: &Inotify) -> Self {
        let state_path = hotspot_state_path();
        let folder = state_path.parent().map(PathBuf::from).unwrap_or_default();
        let watch = inotify
            .add(&folder, inotify::dir_changes())
            .inspect_err(|e| {
                log::warn!(
                    "wifi: the hotspot's state isn't followed yet: {}: {e}",
                    folder.display()
                );
            })
            .ok();
        Self { folder, watch }
    }

    pub(crate) fn is_followed(&self) -> bool {
        self.watch.is_some()
    }

    pub(crate) fn follow_again(&mut self, inotify: &Inotify) -> bool {
        self.watch = inotify.add(&self.folder, inotify::dir_changes()).ok();
        if self.watch.is_some() {
            log::info!("wifi: the hotspot's state is followed again");
        }
        self.watch.is_some()
    }

    pub(crate) fn heard(&mut self, events: &[Event]) {
        let ended = events
            .iter()
            .any(|event| Some(event.wd) == self.watch && event.flags.contains(Happened::IGNORED));
        if ended {
            log::warn!(
                "wifi: {} went away: the hotspot's state is looked for again",
                self.folder.display()
            );
            self.watch = None;
        }
    }
}

#[derive(Deserialize)]
struct StateFile {
    state: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    since: Option<f64>,
}

#[derive(Debug, PartialEq)]
struct GaveUp {
    reason: String,
    since: f64,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct HotspotState {
    pub(crate) shown: Map<String, Value>,
    gave_up: Option<GaveUp>,
    held_by: Option<String>,
}

impl HotspotState {
    #[must_use]
    pub(crate) fn off() -> Self {
        let mut shown = Map::new();
        shown.insert("state".into(), "off".into());
        Self {
            shown,
            ..Self::default()
        }
    }

    #[must_use]
    pub(crate) fn read(text: &str) -> Self {
        Self::read_for(text, &user())
    }

    pub(super) fn read_for(text: &str, own_user: &str) -> Self {
        let (Ok(written), Ok(file)) = (
            serde_json::from_str::<Map<String, Value>>(text),
            serde_json::from_str::<StateFile>(text),
        ) else {
            return Self::off();
        };
        let writer = file.user.filter(|writer| writer != own_user);
        match (file.state.as_str(), writer) {
            (FAILED, None) => Self {
                gave_up: file.since.map(|since| GaveUp {
                    reason: file.detail,
                    since,
                }),
                ..Self::off()
            },
            (FAILED, Some(_)) => Self::off(),
            (_, Some(other)) => Self {
                held_by: Some(other),
                ..Self::off()
            },
            (_, None) => Self {
                shown: written,
                ..Self::default()
            },
        }
    }

    #[must_use]
    pub(crate) fn failed_since(&self, unix_seconds: f64) -> Option<String> {
        self.gave_up
            .as_ref()
            .filter(|gave_up| !gave_up.reason.is_empty() && gave_up.since >= unix_seconds)
            .map(|gave_up| gave_up.reason.clone())
    }

    #[must_use]
    pub(crate) fn in_use_by(&self) -> Option<String> {
        self.held_by
            .as_ref()
            .map(|other| format!("In use by {other}'s hotspot"))
    }
}

pub(super) fn state_word(state: &Map<String, Value>) -> &str {
    state.get("state").and_then(Value::as_str).unwrap_or("off")
}

#[must_use]
pub(crate) fn running(state: &Map<String, Value>, asked: Option<Power>) -> bool {
    match asked {
        Some(power) => power == Power::Start,
        None => state_word(state) != "off",
    }
}
