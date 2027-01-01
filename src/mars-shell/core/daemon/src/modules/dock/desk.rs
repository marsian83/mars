use std::ops::Not;

use serde::Serialize;
use serde_json::Value;

use crate::util::py;

const LATEST_FOCUS: i64 = 0;
const NEVER_FOCUSED: i64 = i64::MAX;
const PICKER_CLASS: &str = "com.marslinux.picker";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Workspace {
    pub id: i64,
    pub name: String,
}

impl Workspace {
    #[must_use]
    pub(super) fn of_focused_monitor(monitors: &Value) -> Option<Workspace> {
        let monitors = monitors.as_array()?;
        let monitor = monitors
            .iter()
            .find(|monitor| py::flag(monitor.get("focused"), false))
            .or_else(|| monitors.first())?;
        let active = monitor.get("activeWorkspace")?;
        Some(Workspace {
            id: active.get("id")?.as_i64()?,
            name: active.get("name")?.as_str()?.to_string(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct DeskWindow {
    pub address: String,
    pub title: String,
    pub minimized: bool,
    pub focused: bool,
    #[serde(skip_serializing_if = "Not::not")]
    pub waiting: bool,
    pub stable_id: String,
    pub w: f64,
    pub h: f64,
    #[serde(skip)]
    pub class: String,
    #[serde(skip)]
    pub focus_order: i64,
}

impl DeskWindow {
    #[must_use]
    pub(super) fn has_a_place_in_the_dock(&self) -> bool {
        self.minimized || self.class != PICKER_CLASS
    }

    fn of_client(client: &Value) -> Option<DeskWindow> {
        let window = DeskWindow::read(client)?;
        let mapped = py::flag(client.get("mapped"), true);
        let back_tab = window.minimized && in_a_group(client);
        (mapped && !back_tab && !window.class.is_empty()).then_some(window)
    }

    #[must_use]
    pub(crate) fn at(clients: &Value, address: &str) -> Option<DeskWindow> {
        clients
            .as_array()?
            .iter()
            .find(|client| client.get("address").and_then(Value::as_str) == Some(address))
            .and_then(DeskWindow::read)
    }

    fn read(client: &Value) -> Option<DeskWindow> {
        let address = client.get("address")?.as_str()?;
        let class = client
            .get("class")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let minimized = py::flag(client.get("hidden"), false);
        let focus_order = client
            .get("focusHistoryID")
            .and_then(Value::as_i64)
            .filter(|order| *order >= LATEST_FOCUS)
            .unwrap_or(NEVER_FOCUSED);
        Some(DeskWindow {
            address: address.to_string(),
            title: client
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            minimized,
            focused: !minimized && focus_order == LATEST_FOCUS,
            waiting: false,
            stable_id: stable_id(client.get("stableId")),
            w: py::number(client.pointer("/size/0"), 0.0),
            h: py::number(client.pointer("/size/1"), 0.0),
            class: class.to_string(),
            focus_order,
        })
    }
}

#[must_use]
pub(super) fn windows_on(clients: &Value, workspace: &Workspace) -> Vec<DeskWindow> {
    clients
        .as_array()
        .into_iter()
        .flatten()
        .filter(|client| py::int_of(client.pointer("/workspace/id")) == workspace.id)
        .filter_map(DeskWindow::of_client)
        .collect()
}

#[must_use]
pub(super) fn windows_anywhere(clients: &Value) -> Vec<DeskWindow> {
    clients
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(DeskWindow::of_client)
        .collect()
}

#[must_use]
pub(super) fn last_used<'windows>(
    windows: impl IntoIterator<Item = &'windows DeskWindow>,
) -> Option<String> {
    windows
        .into_iter()
        .min_by_key(|window| window.focus_order)
        .map(|window| window.address.clone())
}

fn in_a_group(client: &Value) -> bool {
    client
        .get("grouped")
        .and_then(Value::as_array)
        .is_some_and(|members| !members.is_empty())
}

fn stable_id(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn client(address: &str, workspace: i64, focus: i64, hidden: bool) -> Value {
        json!({"address": address, "class": "zen", "title": format!("t{address}"),
               "workspace": {"id": workspace, "name": workspace.to_string()},
               "mapped": true, "hidden": hidden, "grouped": [], "focusHistoryID": focus,
               "stableId": "2a", "size": [800, 600]})
    }

    #[test]
    fn the_desk_is_the_focused_monitors_active_workspace() {
        let monitors = json!([
            {"name": "HDMI-A-1", "focused": false, "activeWorkspace": {"id": 2, "name": "2"}},
            {"name": "eDP-1", "focused": true, "activeWorkspace": {"id": 5, "name": "web"}},
        ]);
        assert_eq!(
            Workspace::of_focused_monitor(&monitors),
            Some(Workspace {
                id: 5,
                name: "web".into()
            })
        );
        assert_eq!(Workspace::of_focused_monitor(&json!([])), None);
    }

    #[test]
    fn the_file_picker_is_in_the_dock_only_while_minimized() {
        let window = |class: &str, minimized: bool| {
            let mut client = client("0xa", 5, 0, minimized);
            client["class"] = json!(class);
            DeskWindow::of_client(&client).unwrap()
        };
        assert!(!window("com.marslinux.picker", false).has_a_place_in_the_dock());
        assert!(window("com.marslinux.picker", true).has_a_place_in_the_dock());
        assert!(window("com.marslinux.inbox", false).has_a_place_in_the_dock());
    }

    #[test]
    fn windows_here_in_hyprlands_order_with_minimized_ones_and_without_a_groups_back_tabs() {
        let mut back_tab = client("0xe", 5, 3, true);
        back_tab["grouped"] = json!(["0xe", "0xd"]);
        let clients = json!([
            client("0xa", 5, 1, false),
            client("0xb", 2, 0, false),
            client("0xc", 5, 2, true),
            client("0xd", 5, 0, false),
            back_tab,
            {"address": "0xf", "class": "", "workspace": {"id": 5}},
        ]);
        let here = Workspace {
            id: 5,
            name: "5".into(),
        };
        let windows = windows_on(&clients, &here);
        let shown: Vec<(&str, bool, bool)> = windows
            .iter()
            .map(|w| (w.address.as_str(), w.minimized, w.focused))
            .collect();
        assert_eq!(
            shown,
            [
                ("0xa", false, false),
                ("0xc", true, false),
                ("0xd", false, true)
            ]
        );
        assert_eq!(windows[0].stable_id, "2a");
        assert_eq!(
            serde_json::to_value(&windows[0]).unwrap(),
            json!({"address": "0xa", "title": "t0xa", "minimized": false, "focused": false,
                   "stable_id": "2a", "w": 800.0, "h": 600.0})
        );
    }
}
