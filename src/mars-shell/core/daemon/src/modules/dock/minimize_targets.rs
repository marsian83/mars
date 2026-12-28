use std::collections::BTreeMap;

use super::lineup::DockApp;
use crate::modules::hypr::socket;
use crate::util::icon_rect::IconRect;

const NO_TARGETS: &str = "";
const TARGETS_MISSING: &str = "missing";

pub(super) type IconSlots = BTreeMap<String, IconRect>;

#[derive(Debug, Default)]
pub(super) struct MinimizeTargets {
    sent: Option<String>,
    missing_told: bool,
}

impl MinimizeTargets {
    pub(super) fn forget_sent(&mut self) {
        self.sent = None;
    }

    #[must_use]
    pub(super) fn keep_if_new(&mut self, targets: String) -> Option<String> {
        if self.sent.as_ref() == Some(&targets) {
            return None;
        }
        self.sent = Some(targets.clone());
        Some(targets)
    }

    pub(super) async fn send_if_new(&mut self, targets: String) {
        let Some(targets) = self.keep_if_new(targets) else {
            return;
        };
        let code = format!(
            "local float = hl.plugin and hl.plugin.mars_float \
             if float and float.targets then float.targets([[{targets}]]) return 'ok' end \
             return '{TARGETS_MISSING}'"
        );
        match socket::lua_returned(&code).await {
            Ok(answer) if answer == TARGETS_MISSING => {
                if !self.missing_told {
                    self.missing_told = true;
                    log::debug!("dock: mars_float has no targets(); windows minimize in place");
                }
            }
            Ok(_) => {}
            Err(error) => {
                self.sent = None;
                log::debug!("dock: minimize targets not sent: {error}");
            }
        }
    }
}

#[must_use]
pub(super) fn targets_text(shown: bool, apps: &[DockApp], slots: &IconSlots) -> String {
    if !shown {
        return NO_TARGETS.to_string();
    }
    let lines: Vec<String> = apps
        .iter()
        .filter_map(|app| Some((slots.get(&app.id)?, &app.windows)))
        .flat_map(|(icon, windows)| {
            windows
                .iter()
                .map(move |window| format!("{} {icon}", window.address))
        })
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::super::desk::DeskWindow;
    use super::*;

    fn window(address: &str) -> DeskWindow {
        DeskWindow {
            address: address.into(),
            title: String::new(),
            minimized: false,
            focused: false,
            waiting: false,
            stable_id: String::new(),
            w: 800.0,
            h: 600.0,
            class: String::new(),
            focus_order: 1,
        }
    }

    fn app(id: &str, addresses: &[&str]) -> DockApp {
        DockApp {
            id: id.into(),
            name: id.into(),
            icon: String::new(),
            pinned: false,
            windows: addresses.iter().map(|address| window(address)).collect(),
        }
    }

    fn slots() -> IconSlots {
        IconSlots::from([
            (
                "zen".to_string(),
                IconRect {
                    x: 900,
                    y: 1030,
                    w: 48,
                    h: 48,
                },
            ),
            (
                "mpv".to_string(),
                IconRect {
                    x: 956,
                    y: 1030,
                    w: 48,
                    h: 48,
                },
            ),
        ])
    }

    #[test]
    fn every_window_here_aims_at_its_apps_icon_and_an_app_without_one_is_left_out() {
        let apps = [
            app("zen", &["0xa", "0xc"]),
            app("files", &["0xd"]),
            app("mpv", &["0xb"]),
        ];
        assert_eq!(
            targets_text(true, &apps, &slots()),
            "0xa 900,1030,48,48\n0xc 900,1030,48,48\n0xb 956,1030,48,48"
        );
    }

    #[test]
    fn a_hidden_dock_clears_the_targets() {
        let apps = [app("zen", &["0xa"])];
        assert_eq!(targets_text(false, &apps, &slots()), "");
        assert_eq!(targets_text(true, &[], &slots()), "");
    }

    #[test]
    fn the_same_targets_are_sent_once_and_again_after_the_plugin_reloads() {
        let mut targets = MinimizeTargets::default();
        assert_eq!(targets.keep_if_new(String::new()), Some(String::new()));
        assert_eq!(targets.keep_if_new(String::new()), None);
        let one = "0xa 900,1030,48,48".to_string();
        assert_eq!(targets.keep_if_new(one.clone()), Some(one.clone()));
        assert_eq!(targets.keep_if_new(one.clone()), None);
        targets.forget_sent();
        assert_eq!(targets.keep_if_new(one.clone()), Some(one));
    }
}
