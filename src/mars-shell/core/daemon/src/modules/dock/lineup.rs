use std::collections::HashMap;

use serde::Serialize;

use super::desk::DeskWindow;
use super::named::{Named, desktop_file};
use super::steam_games::SteamGames;
use crate::util::desktop::AppIndex;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct DockApp {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub pinned: bool,
    pub windows: Vec<DeskWindow>,
}

impl DockApp {
    fn of(named: Named, pinned: bool) -> DockApp {
        DockApp {
            id: named.id,
            name: named.name,
            icon: named.icon,
            pinned,
            windows: Vec::new(),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Arrivals {
    first_seen_first_by_desk: HashMap<i64, Vec<String>>,
}

impl Arrivals {
    fn follow(&mut self, workspace: i64, here_oldest_first: &[&str]) -> &[String] {
        let seen = self.first_seen_first_by_desk.entry(workspace).or_default();
        seen.retain(|app| here_oldest_first.contains(&app.as_str()));
        for app in here_oldest_first {
            if !seen.iter().any(|known| known == app) {
                seen.push((*app).to_string());
            }
        }
        if seen.is_empty() {
            self.first_seen_first_by_desk.remove(&workspace);
        }
        self.first_seen_first_by_desk
            .get(&workspace)
            .map_or(&[], Vec::as_slice)
    }
}

pub(super) struct Desk<'desk> {
    pub workspace: i64,
    pub windows: Vec<DeskWindow>,
    pub pins: &'desk [String],
    pub apps: &'desk AppIndex,
    pub steam_games: &'desk SteamGames,
}

#[must_use]
pub(super) fn lineup(desk: Desk<'_>, arrivals: &mut Arrivals) -> Vec<DockApp> {
    let owners: Vec<Named> = desk
        .windows
        .iter()
        .map(|window| Named::of_class(&window.class, desk.apps, desk.steam_games))
        .collect();
    let here: Vec<&str> = owners.iter().map(|owner| owner.id.as_str()).collect();
    let mut row: Vec<DockApp> = desk
        .pins
        .iter()
        .filter_map(|pin| desk.apps.entry(&desktop_file(pin)))
        .map(|entry| DockApp::of(Named::of_entry(entry), true))
        .collect();
    for seen in arrivals.follow(desk.workspace, &here) {
        if desk.pins.contains(seen) {
            continue;
        }
        if let Some(owner) = owners.iter().find(|owner| owner.id == *seen) {
            row.push(DockApp::of(owner.clone(), false));
        }
    }
    for (window, owner) in desk.windows.into_iter().zip(&owners) {
        if let Some(app) = row.iter_mut().find(|app| app.id == owner.id) {
            app.windows.push(window);
        }
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::desktop::Entry;
    use crate::util::steam::game::Game;

    fn entry(id: &str, name: &str, wm_class: Option<&str>) -> Entry {
        Entry {
            id: desktop_file(id),
            name: name.into(),
            icon: Some(id.into()),
            wm_class: wm_class.map(String::from),
            ..Entry::default()
        }
    }

    fn installed() -> AppIndex {
        AppIndex::of(&[
            entry("com.marslinux.files", "Files", None),
            entry("zen", "Zen Browser", Some("zen")),
            entry("com.mitchellh.ghostty", "Ghostty", None),
            entry("mpv", "mpv Media Player", None),
            entry("org.gnome.Calculator", "Calculator", None),
        ])
    }

    fn window(address: &str, class: &str) -> DeskWindow {
        DeskWindow {
            address: address.into(),
            title: String::new(),
            minimized: false,
            focused: false,
            waiting: false,
            stable_id: String::new(),
            w: 800.0,
            h: 600.0,
            class: class.into(),
            focus_order: 1,
        }
    }

    fn pins() -> Vec<String> {
        ["com.marslinux.files", "zen", "gone.app"]
            .map(String::from)
            .to_vec()
    }

    fn ids_and_windows(row: &[DockApp]) -> Vec<(&str, Vec<&str>)> {
        row.iter()
            .map(|app| {
                let windows = app.windows.iter().map(|w| w.address.as_str()).collect();
                (app.id.as_str(), windows)
            })
            .collect()
    }

    #[test]
    fn pinned_apps_come_first_then_the_others_here_in_the_order_they_arrived() {
        let apps = installed();
        let pins = pins();
        let mut arrivals = Arrivals::default();
        let windows = vec![
            window("0x1", "mpv"),
            window("0x2", "zen"),
            window("0x3", "com.mitchellh.ghostty"),
            window("0x4", "mpv"),
            window("0x5", "steam_app_42"),
        ];
        let desk = Desk {
            workspace: 1,
            windows,
            pins: &pins,
            apps: &apps,
            steam_games: &SteamGames::default(),
        };
        let row = lineup(desk, &mut arrivals);
        assert_eq!(
            ids_and_windows(&row),
            [
                ("com.marslinux.files", vec![]),
                ("zen", vec!["0x2"]),
                ("mpv", vec!["0x1", "0x4"]),
                ("com.mitchellh.ghostty", vec!["0x3"]),
                ("steam_app_42", vec!["0x5"]),
            ]
        );
        assert!(row[1].pinned && !row[2].pinned);
        assert_eq!(row[1].name, "Zen Browser");
        assert_eq!(row[4].name, "steam_app_42");
        assert_eq!(row[4].icon, "");
    }

    #[test]
    fn an_app_that_arrives_goes_last_and_one_whose_last_window_left_goes() {
        let apps = installed();
        let pins = pins();
        let mut arrivals = Arrivals::default();
        let no_games = SteamGames::default();
        let desk = |windows: Vec<DeskWindow>, workspace: i64| Desk {
            workspace,
            windows,
            pins: &pins,
            apps: &apps,
            steam_games: &no_games,
        };
        let first = vec![window("0x1", "mpv"), window("0x2", "com.mitchellh.ghostty")];
        assert_eq!(lineup(desk(first, 1), &mut arrivals).len(), 4);
        let later = vec![
            window("0x0", "org.gnome.calculator"),
            window("0x2", "com.mitchellh.ghostty"),
            window("0x1", "mpv"),
        ];
        let row = lineup(desk(later, 1), &mut arrivals);
        let order: Vec<&str> = row.iter().skip(2).map(|app| app.id.as_str()).collect();
        assert_eq!(
            order,
            ["mpv", "com.mitchellh.ghostty", "org.gnome.Calculator"]
        );
        let row = lineup(
            desk(vec![window("0x2", "com.mitchellh.ghostty")], 1),
            &mut arrivals,
        );
        let order: Vec<&str> = row.iter().skip(2).map(|app| app.id.as_str()).collect();
        assert_eq!(order, ["com.mitchellh.ghostty"]);
    }

    #[test]
    fn another_desk_starts_its_own_arrivals_in_window_order() {
        let apps = installed();
        let pins = pins();
        let mut arrivals = Arrivals::default();
        let no_games = SteamGames::default();
        let desk = |windows: Vec<DeskWindow>, workspace: i64| Desk {
            workspace,
            windows,
            pins: &pins,
            apps: &apps,
            steam_games: &no_games,
        };
        assert_eq!(
            lineup(desk(vec![window("0x1", "mpv")], 1), &mut arrivals).len(),
            3
        );
        let windows = vec![window("0x2", "com.mitchellh.ghostty"), window("0x1", "mpv")];
        let row = lineup(desk(windows, 2), &mut arrivals);
        let order: Vec<&str> = row.iter().skip(2).map(|app| app.id.as_str()).collect();
        assert_eq!(order, ["com.mitchellh.ghostty", "mpv"]);
    }

    #[test]
    fn a_desk_keeps_its_arrival_order_while_another_desk_is_shown() {
        let apps = installed();
        let pins = pins();
        let mut arrivals = Arrivals::default();
        let no_games = SteamGames::default();
        let desk = |windows: Vec<DeskWindow>, workspace: i64| Desk {
            workspace,
            windows,
            pins: &pins,
            apps: &apps,
            steam_games: &no_games,
        };
        let _first = lineup(desk(vec![window("0x2", "mpv")], 1), &mut arrivals);
        let both = || vec![window("0x1", "com.mitchellh.ghostty"), window("0x2", "mpv")];
        let _both = lineup(desk(both(), 1), &mut arrivals);
        let _elsewhere = lineup(desk(vec![window("0x3", "mpv")], 2), &mut arrivals);
        let row = lineup(desk(both(), 1), &mut arrivals);
        let order: Vec<&str> = row.iter().skip(2).map(|app| app.id.as_str()).collect();
        assert_eq!(order, ["mpv", "com.mitchellh.ghostty"]);
    }

    #[test]
    fn a_window_says_it_is_waiting_only_while_it_is() {
        let told = |waiting| {
            let window = DeskWindow {
                waiting,
                ..window("0x1", "mpv")
            };
            serde_json::to_value(window).unwrap()["waiting"].clone()
        };
        assert_eq!(told(true), true);
        assert!(told(false).is_null());
    }

    #[test]
    fn a_proton_game_takes_its_shortcuts_entry_else_steams_own_name_and_icon() {
        let shortcut = Entry {
            exec: "steam steam://rungameid/70".into(),
            ..entry("Half-Life", "Half-Life", None)
        };
        let steam_games = SteamGames::knowing(
            "steam_app_80",
            Game {
                name: "Portal".into(),
                icon: Some("/steam/80.jpg".into()),
            },
        );
        let desk = Desk {
            workspace: 1,
            windows: vec![window("0x1", "steam_app_70"), window("0x2", "steam_app_80")],
            pins: &[],
            apps: &AppIndex::of(&[shortcut]),
            steam_games: &steam_games,
        };
        let row = lineup(desk, &mut Arrivals::default());
        let shown: Vec<(&str, &str, &str)> = row
            .iter()
            .map(|app| (app.id.as_str(), app.name.as_str(), app.icon.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Half-Life", "Half-Life", "Half-Life"),
                ("steam_app_80", "Portal", "/steam/80.jpg"),
            ]
        );
    }
}
