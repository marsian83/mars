use serde::Deserialize;
use serde_json::{Value, json};

use crate::hub::{Follower, Hub};

pub(in crate::modules) const TOPIC: &str = "settings.window";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub(super) struct WindowState {
    pub open: bool,
    pub generation: u64,
}

#[derive(Clone, Copy)]
pub(super) enum Seen {
    Closed,
    Started,
    Adopted,
}

impl WindowState {
    #[must_use]
    pub(super) fn after(last: Option<WindowState>, seen: Seen) -> WindowState {
        let open = !matches!(seen, Seen::Closed);
        let Some(last) = last else {
            return WindowState {
                open,
                generation: 0,
            };
        };
        let changed = last.open != open && !matches!(seen, Seen::Adopted);
        WindowState {
            open,
            generation: last.generation + u64::from(changed),
        }
    }

    #[must_use]
    pub(super) fn published(hub: &Hub) -> Option<WindowState> {
        serde_json::from_value(hub.get(TOPIC)?).ok()
    }

    #[must_use]
    pub(super) fn to_value(self, started_pid: Option<u32>) -> Value {
        json!({ "open": self.open, "generation": self.generation, "pid": started_pid })
    }
}

pub(in crate::modules) struct SettingsWindow {
    hub: Hub,
    changes: Follower,
    seen_generation: Option<u64>,
}

impl SettingsWindow {
    #[must_use]
    pub(in crate::modules) fn followed(hub: &Hub) -> SettingsWindow {
        SettingsWindow {
            changes: hub.follow(&[TOPIC]),
            hub: hub.clone(),
            seen_generation: None,
        }
    }

    #[must_use]
    pub(in crate::modules) fn open_generation(hub: &Hub) -> Option<u64> {
        WindowState::published(hub)
            .filter(|window| window.open)
            .map(|window| window.generation)
    }

    #[must_use]
    pub(in crate::modules) fn pid_started_by_core(hub: &Hub) -> Option<u32> {
        let pid = hub.get(TOPIC)?.get("pid")?.as_u64()?;
        u32::try_from(pid).ok()
    }

    pub(in crate::modules) async fn left_over(&mut self) {
        loop {
            if let Some(window) = WindowState::published(&self.hub) {
                let left_over = match self.seen_generation.replace(window.generation) {
                    None => !window.open,
                    Some(seen) => seen != window.generation,
                };
                if left_over {
                    return;
                }
            }
            self.changes.changed_topics().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(open: bool, generation: u64) -> WindowState {
        WindowState { open, generation }
    }

    #[test]
    fn the_generation_grows_whenever_open_changes() {
        assert_eq!(WindowState::after(None, Seen::Closed), state(false, 0));
        assert_eq!(
            WindowState::after(Some(state(false, 0)), Seen::Started),
            state(true, 1)
        );
        assert_eq!(
            WindowState::after(Some(state(true, 1)), Seen::Closed),
            state(false, 2)
        );
        assert_eq!(
            WindowState::after(Some(state(false, 2)), Seen::Closed),
            state(false, 2)
        );
    }

    #[test]
    fn a_window_that_closed_while_the_module_restarted_still_changes_the_generation() {
        assert_eq!(
            WindowState::after(Some(state(true, 3)), Seen::Closed),
            state(false, 4)
        );
    }

    #[test]
    fn finding_a_window_started_before_this_core_keeps_the_generation() {
        assert_eq!(
            WindowState::after(Some(state(true, 3)), Seen::Adopted),
            state(true, 3)
        );
        assert_eq!(
            WindowState::after(Some(state(false, 3)), Seen::Adopted),
            state(true, 3)
        );
        assert_eq!(WindowState::after(None, Seen::Adopted), state(true, 0));
    }
}
