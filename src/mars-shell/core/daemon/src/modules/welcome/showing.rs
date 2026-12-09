use std::collections::BTreeSet;

use serde_json::Value;

use super::trying::TryKey;
use crate::hub::Hub;

const UI_SHOWN: &str = "ui.shown";
const SETTINGS_WINDOW: &str = "settings.window";
const SETTINGS_PAGE: &str = "settings.page";
const SHORTCUTS_PAGE: &str = "shortcuts";
pub(super) const PANEL: &str = "welcome";
pub(super) const TOPICS: [&str; 3] = [UI_SHOWN, SETTINGS_WINDOW, SETTINGS_PAGE];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Showing {
    surfaces: BTreeSet<String>,
    ui_connected: bool,
    settings_open: bool,
    shortcuts_opens: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) opened: Vec<TryKey>,
    pub(super) closed: Vec<TryKey>,
}

impl Showing {
    #[must_use]
    pub(super) fn of(hub: &Hub) -> Showing {
        Showing::from_topics(
            hub.get(UI_SHOWN).as_ref(),
            hub.get(SETTINGS_WINDOW).as_ref(),
            hub.get(SETTINGS_PAGE).as_ref(),
        )
    }

    #[must_use]
    pub(super) fn from_topics(
        shown: Option<&Value>,
        window: Option<&Value>,
        page: Option<&Value>,
    ) -> Showing {
        let surfaces = shown
            .and_then(|shown| shown.get("surfaces"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect();
        let flag = |state: Option<&Value>, key: &str| {
            state
                .and_then(|state| state.get(key))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        };
        let shortcuts_opens = page
            .filter(|page| page.get("page").and_then(Value::as_str) == Some(SHORTCUTS_PAGE))
            .and_then(|page| page.get("opens"))
            .and_then(Value::as_u64);
        Showing {
            surfaces,
            ui_connected: flag(shown, "ui"),
            settings_open: flag(window, "open"),
            shortcuts_opens,
        }
    }

    #[must_use]
    pub(super) const fn ui_connected(&self) -> bool {
        self.ui_connected
    }

    #[must_use]
    pub(super) fn welcome_shows(&self) -> bool {
        self.surfaces.contains(PANEL)
    }

    #[must_use]
    pub(super) fn shows(&self, key: TryKey) -> bool {
        key.surface()
            .is_some_and(|surface| self.surfaces.contains(surface))
    }

    #[must_use]
    pub(super) fn change_to(&self, now: &Showing) -> Change {
        Change {
            opened: TryKey::ALL
                .into_iter()
                .filter(|key| self.opened_in(now, *key))
                .collect(),
            closed: TryKey::ALL
                .into_iter()
                .filter(|key| self.closed_in(now, *key))
                .collect(),
        }
    }

    fn opened_in(&self, now: &Showing, key: TryKey) -> bool {
        match key {
            TryKey::Shortcuts => {
                now.shortcuts_opens.is_some() && now.shortcuts_opens != self.shortcuts_opens
            }
            TryKey::Launcher | TryKey::Overview | TryKey::Lens => {
                now.shows(key) && !self.shows(key)
            }
        }
    }

    fn closed_in(&self, now: &Showing, key: TryKey) -> bool {
        match key {
            TryKey::Shortcuts => self.settings_open && !now.settings_open,
            TryKey::Launcher | TryKey::Overview | TryKey::Lens => {
                self.shows(key) && !now.shows(key)
            }
        }
    }
}
