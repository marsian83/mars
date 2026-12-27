use serde::Serialize;
use serde_json::Value;

use crate::modules::dock::{DeskWindow, Named, SteamGames};
use crate::util::desktop::AppIndex;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(super) struct ListedWindow {
    #[serde(flatten)]
    pub window: DeskWindow,
    pub app: String,
    pub name: String,
    pub icon: String,
}

impl ListedWindow {
    pub(super) fn of(window: DeskWindow, apps: &AppIndex, steam_games: &SteamGames) -> Self {
        let owner = Named::of_class(&window.class, apps, steam_games);
        ListedWindow {
            window,
            app: owner.id,
            name: owner.name,
            icon: owner.icon,
        }
    }
}

#[must_use]
pub(super) fn windows_at(clients: &Value, addresses: &[String]) -> Vec<DeskWindow> {
    addresses
        .iter()
        .filter_map(|address| DeskWindow::at(clients, address))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn windows_come_in_the_order_they_were_named_whatever_hyprlands_is() {
        let client = |address: &str, class: &str, hidden: bool| {
            json!({"address": address, "class": class, "title": "t", "mapped": true,
                   "hidden": hidden, "grouped": [], "focusHistoryID": 0, "stableId": "1",
                   "size": [800, 600]})
        };
        let clients = json!([
            client("0xa", "zen", false),
            client("0xb", "", false),
            client("0xc", "zen", true),
        ]);
        let named = ["0xc", "0xgone", "0xb", "0xa"].map(String::from);
        let windows = windows_at(&clients, &named);
        let shown: Vec<(&str, bool)> = windows
            .iter()
            .map(|window| (window.address.as_str(), window.minimized))
            .collect();
        assert_eq!(shown, [("0xc", true), ("0xb", false), ("0xa", false)]);
    }

    #[test]
    fn a_listed_window_says_what_it_is_and_whose() {
        let client = json!([{"address": "0xa", "class": "mpv", "title": "Film", "hidden": true,
                             "grouped": [], "stableId": "2a", "size": [800, 600]}]);
        let window = windows_at(&client, &["0xa".into()]).remove(0);
        let listed = ListedWindow::of(window, &AppIndex::of(&[]), &SteamGames::default());
        assert_eq!(
            serde_json::to_value(listed).unwrap(),
            json!({"address": "0xa", "title": "Film", "minimized": true, "focused": false,
                   "stable_id": "2a", "w": 800.0, "h": 600.0,
                   "app": "mpv", "name": "mpv", "icon": ""})
        );
    }
}
