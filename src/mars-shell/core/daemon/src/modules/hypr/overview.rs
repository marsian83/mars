use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::io;

use serde_json::Value;
use serde_json::json;

use super::monitor;
use super::monitor::Monitor;
use super::rows::PERSISTENT;
use super::rows::key;
use super::rows::label;
use super::socket::query;
use super::window_opacity::WindowOpacities;
use crate::modules::bar::Numbering;
use crate::util::py;

const NEW_LABEL: &str = "+";
const UNFOCUSED_AGE: i64 = 99;

pub(super) struct Answers {
    pub monitors: Value,
    pub workspaces: Value,
    pub clients: Value,
    pub opacities: WindowOpacities,
    pub rounding: i64,
}

pub(super) async fn read(monitor: Option<&str>, numbering: Numbering) -> io::Result<Option<Value>> {
    let (monitors, workspaces, clients, rounding) = tokio::join!(
        query("monitors"),
        query("workspaces"),
        query("clients"),
        query("getoption decoration:rounding"),
    );
    let clients = clients?;
    let answers = Answers {
        monitors: monitors?,
        workspaces: workspaces?,
        opacities: WindowOpacities::read(&clients).await,
        clients,
        rounding: py::int_of(rounding.ok().as_ref().and_then(|r| r.get("int"))),
    };
    Ok(model(&answers, monitor, numbering))
}

fn chosen_monitor<'a>(monitors: &'a [Monitor], wanted: Option<&str>) -> Option<&'a Monitor> {
    match wanted {
        Some(name) => monitors.iter().find(|m| m.name == name),
        None => monitor::focused_or_first(monitors),
    }
}

#[must_use]
pub(super) fn model(
    answers: &Answers,
    wanted: Option<&str>,
    numbering: Numbering,
) -> Option<Value> {
    let monitors = Monitor::all(&answers.monitors);
    let monitor = chosen_monitor(&monitors, wanted)?;
    let name = monitor.name.as_str();
    let size = monitor.logical_size();
    let origin = (f64::from(monitor.x), f64::from(monitor.y));
    let active = monitor.active_workspace?;
    let mut spaces = workspace_ids(&answers.workspaces, name, active);
    place_windows(&mut spaces, answers, origin);
    let new_num = spaces.keys().next_back().copied().unwrap_or(0) + 1;
    let mut rows: Vec<Value> = spaces
        .into_iter()
        .map(|(num, windows)| {
            json!({"num": num, "label": label(num, numbering), "key": key(num, numbering),
                   "new": false, "windows": windows})
        })
        .collect();
    rows.push(
        json!({"num": new_num, "label": NEW_LABEL, "key": NEW_LABEL, "new": true, "windows": []}),
    );
    Some(json!({
        "monitor": name,
        "width": size.width,
        "height": size.height,
        "pixel_width": monitor.pixel_width,
        "reserved": monitor.reserved,
        "active": active,
        "rounding": answers.rounding,
        "workspaces": rows,
    }))
}

fn workspace_ids(workspaces: &Value, monitor: &str, active: i64) -> BTreeMap<i64, Vec<Value>> {
    let all: Vec<(i64, bool)> = workspaces
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| {
            let num = Some(py::int_of(w.get("id"))).filter(|n| *n > 0)?;
            Some((num, w["monitor"].as_str() == Some(monitor)))
        })
        .collect();
    let elsewhere: BTreeSet<i64> = all
        .iter()
        .filter(|(_, here)| !here)
        .map(|(n, _)| *n)
        .collect();
    let mut ids: BTreeSet<i64> = all
        .iter()
        .filter(|(_, here)| *here)
        .map(|(n, _)| *n)
        .collect();
    ids.extend(PERSISTENT.filter(|n| !elsewhere.contains(n)));
    ids.insert(active);
    ids.into_iter().map(|n| (n, Vec::new())).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Stacking {
    fullscreen: bool,
    floating: bool,
    recency: i64,
}

fn place_windows(spaces: &mut BTreeMap<i64, Vec<Value>>, answers: &Answers, origin: (f64, f64)) {
    let mut placed: BTreeMap<i64, Vec<(Value, Stacking)>> = BTreeMap::new();
    for client in answers.clients.as_array().into_iter().flatten() {
        let num = py::int_of(client.pointer("/workspace/id"));
        if !spaces.contains_key(&num) || !shown(client) {
            continue;
        }
        let floating = py::flag(client.get("floating"), false);
        let fullscreen = py::flag(client.get("fullscreen"), false);
        let age = client
            .get("focusHistoryID")
            .map_or(UNFOCUSED_AGE, |age| py::int_of(Some(age)));
        let window = json!({
            "address": client["address"].as_str().unwrap_or(""),
            "stable_id": stable_id(&client["stableId"]),
            "title": client["title"].as_str().unwrap_or(""),
            "class": client["class"].as_str().unwrap_or(""),
            "x": py::number(client["at"].get(0), 0.0) - origin.0,
            "y": py::number(client["at"].get(1), 0.0) - origin.1,
            "w": py::number(client["size"].get(0), 0.0),
            "h": py::number(client["size"].get(1), 0.0),
            "floating": floating,
            "fullscreen": fullscreen,
            "opacity": answers.opacities.of(client),
        });
        placed.entry(num).or_default().push((
            window,
            Stacking {
                fullscreen,
                floating,
                recency: -age,
            },
        ));
    }
    for (num, mut windows) in placed {
        windows.sort_by_key(|(_, order)| *order);
        if let Some(space) = spaces.get_mut(&num) {
            space.extend(windows.into_iter().map(|(w, _)| w));
        }
    }
}

pub(super) fn shown(client: &Value) -> bool {
    py::flag(client.get("mapped"), true) && !py::flag(client.get("hidden"), false)
}

fn stable_id(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::window_opacity::Glass;
    use super::super::window_opacity::RuleOpacity;
    use super::*;

    fn answers() -> Answers {
        Answers {
            monitors: json!([
                {"name": "HDMI-A-1", "focused": false, "x": 0, "y": 0, "width": 1920,
                 "height": 1080, "scale": 1.0, "transform": 0, "reserved": [0, 0, 0, 0],
                 "activeWorkspace": {"id": 3}},
                {"name": "eDP-1", "focused": true, "x": 1920, "y": 0, "width": 2880,
                 "height": 1800, "scale": 1.6, "transform": 0, "reserved": [0, 30, 0, 0],
                 "activeWorkspace": {"id": 7}},
            ]),
            workspaces: json!([
                {"id": 3, "monitor": "HDMI-A-1"},
                {"id": 7, "monitor": "eDP-1"},
                {"id": 2, "monitor": "eDP-1"},
                {"id": -98, "monitor": "eDP-1"},
            ]),
            clients: json!([
                {"address": "0xa", "stableId": "1f", "title": "t", "class": "old", "workspace": {"id": 7},
                 "at": [1930, 40], "size": [800, 600], "floating": false, "fullscreen": 0,
                 "focusHistoryID": 2, "mapped": true, "hidden": false},
                {"address": "0xb", "stableId": "20", "title": "t", "class": "float", "workspace": {"id": 7},
                 "at": [2000, 100], "size": [300, 200], "floating": true, "fullscreen": 0,
                 "focusHistoryID": 3, "mapped": true, "hidden": false},
                {"address": "0xc", "stableId": "21", "title": "t", "class": "new", "workspace": {"id": 7},
                 "at": [2730, 40], "size": [800, 600], "floating": false, "fullscreen": 0,
                 "focusHistoryID": 0, "mapped": true, "hidden": false},
                {"address": "0xd", "stableId": "22", "title": "t", "class": "tab", "workspace": {"id": 7},
                 "at": [2730, 40], "size": [800, 600], "floating": false, "fullscreen": 0,
                 "focusHistoryID": 1, "mapped": true, "hidden": true},
                {"address": "0xe", "stableId": "23", "title": "t", "class": "there", "workspace": {"id": 3},
                 "at": [0, 0], "size": [800, 600], "floating": false, "fullscreen": 0,
                 "focusHistoryID": 4, "mapped": true, "hidden": false},
            ]),
            opacities: WindowOpacities {
                glass: Glass {
                    focused: 0.9,
                    others: 0.8,
                    fullscreen: 1.0,
                },
                rules: BTreeMap::from([
                    (
                        "0xa".to_string(),
                        RuleOpacity {
                            factor: 0.5,
                            alone: false,
                        },
                    ),
                    (
                        "0xb".to_string(),
                        RuleOpacity {
                            factor: 1.0,
                            alone: true,
                        },
                    ),
                ]),
            },
            rounding: 5,
        }
    }

    #[test]
    fn a_window_is_as_see_through_as_hyprland_draws_it() {
        let m = model(&answers(), None, Numbering::default()).unwrap();
        let seven = &m["workspaces"][4]["windows"];
        let opacity = |class: &str| {
            let window = seven
                .as_array()
                .unwrap()
                .iter()
                .find(|w| w["class"] == class);
            window.unwrap()["opacity"].as_f64().unwrap()
        };
        assert!((opacity("new") - 0.9).abs() < 1e-9);
        assert!((opacity("old") - 0.4).abs() < 1e-9);
        assert!((opacity("float") - 1.0).abs() < 1e-9);
    }

    #[test]
    fn focused_monitor_with_persistent_slots_and_a_new_card() {
        let m = model(&answers(), None, Numbering::default()).unwrap();
        let nums: Vec<i64> = m["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w["num"].as_i64().unwrap())
            .collect();
        assert_eq!(nums, vec![1, 2, 4, 5, 7, 8]);
        assert_eq!(m["workspaces"][5]["new"], json!(true));
        assert_eq!(m["workspaces"][0]["label"], json!("\u{f405}"));
        assert_eq!(m["workspaces"][0]["key"], json!("0"));
        assert_eq!(m["workspaces"][5]["key"], json!("+"));
        assert_eq!(m["width"], json!(1800));
        assert_eq!(m["active"], json!(7));
    }

    #[test]
    fn windows_tiled_before_floating_older_first_relative_to_the_monitor() {
        let m = model(&answers(), None, Numbering::default()).unwrap();
        let seven = &m["workspaces"][4]["windows"];
        let classes: Vec<&str> = seven
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w["class"].as_str().unwrap())
            .collect();
        assert_eq!(classes, vec!["old", "new", "float"]);
        assert_eq!(seven[0]["x"], json!(10.0));
        assert_eq!(seven[0]["stable_id"], json!("1f"));
    }

    #[test]
    fn numbered_from_one_each_card_carries_the_key_that_takes_you_there() {
        let m = model(&answers(), None, Numbering::FromOne).unwrap();
        let cards: Vec<(&str, &Value)> = m["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| (w["label"].as_str().unwrap(), &w["key"]))
            .collect();
        assert_eq!(
            cards,
            [
                ("1", &json!("1")),
                ("2", &json!("2")),
                ("4", &json!("4")),
                ("5", &json!("5")),
                ("7", &json!("7")),
                ("+", &json!("+")),
            ]
        );
    }

    #[test]
    fn a_named_monitor_is_shown_instead_of_the_focused_one() {
        let m = model(&answers(), Some("HDMI-A-1"), Numbering::default()).unwrap();
        assert_eq!(m["active"], json!(3));
        assert!(model(&answers(), Some("DP-9"), Numbering::default()).is_none());
    }
}
