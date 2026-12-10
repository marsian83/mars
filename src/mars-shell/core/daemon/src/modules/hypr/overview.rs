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
use super::strip;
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
    pub strips_run_right: bool,
}

pub(super) async fn read(monitor: Option<&str>, numbering: Numbering) -> io::Result<Option<Value>> {
    let (monitors, workspaces, clients, rounding, direction) = tokio::join!(
        query("monitors"),
        query("workspaces"),
        query("clients"),
        query("getoption decoration:rounding"),
        query(strip::DIRECTION_OPTION),
    );
    let clients = clients?;
    let answers = Answers {
        monitors: monitors?,
        workspaces: workspaces?,
        opacities: WindowOpacities::read(&clients).await,
        clients,
        rounding: py::int_of(rounding.ok().as_ref().and_then(|r| r.get("int"))),
        strips_run_right: strip::runs_right(direction.ok().as_ref()),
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
    let screen = (f64::from(size.width), f64::from(size.height));
    let mut spaces = workspace_ids(&answers.workspaces, name, active);
    place_windows(&mut spaces, answers, origin, screen);
    let strips = if answers.strips_run_right {
        open_strips(&answers.workspaces)
    } else {
        BTreeSet::new()
    };
    let new_num = spaces.keys().next_back().copied().unwrap_or(0) + 1;
    let mut rows: Vec<Value> = spaces
        .into_iter()
        .map(|(num, windows)| {
            let columns: &[Value] = if strips.contains(&num) { &windows } else { &[] };
            let hidden = strip::hidden_counts(columns, screen.0);
            json!({"num": num, "label": label(num, numbering), "key": key(num, numbering),
                   "new": false, "hidden": hidden, "windows": windows})
        })
        .collect();
    rows.push(
        json!({"num": new_num, "label": NEW_LABEL, "key": NEW_LABEL, "new": true,
                     "hidden": strip::hidden_counts(&[], screen.0), "windows": []}),
    );
    Some(json!({
        "monitor": name,
        "focused": monitor.focused,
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

fn open_strips(workspaces: &Value) -> BTreeSet<i64> {
    workspaces
        .as_array()
        .into_iter()
        .flatten()
        .filter(|w| w["tiledLayout"].as_str() == Some(strip::SCROLLING_LAYOUT))
        .filter(|w| !py::flag(w.get("hasfullscreen"), false))
        .map(|w| py::int_of(w.get("id")))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Stacking {
    fullscreen: bool,
    floating: bool,
    recency: i64,
}

fn place_windows(
    spaces: &mut BTreeMap<i64, Vec<Value>>,
    answers: &Answers,
    origin: (f64, f64),
    screen: (f64, f64),
) {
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
        let x = py::number(client["at"].get(0), 0.0) - origin.0;
        let y = py::number(client["at"].get(1), 0.0) - origin.1;
        let w = py::number(client["size"].get(0), 0.0);
        let h = py::number(client["size"].get(1), 0.0);
        let window = json!({
            "address": client["address"].as_str().unwrap_or(""),
            "stable_id": stable_id(&client["stableId"]),
            "title": client["title"].as_str().unwrap_or(""),
            "class": client["class"].as_str().unwrap_or(""),
            "x": x,
            "y": y,
            "w": w,
            "h": h,
            "in_view": strip::in_view(x, y, w, h, screen),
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
            strips_run_right: true,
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
    fn a_scrolling_workspace_counts_the_columns_hidden_past_each_edge() {
        let mut read = answers();
        read.workspaces[1]["tiledLayout"] = json!("scrolling");
        read.clients[0]["at"] = json!([1920 - 900, 40]);
        let m = model(&read, None, Numbering::default()).unwrap();
        let seven = &m["workspaces"][4];
        assert_eq!(seven["hidden"], json!({"before": 1, "after": 0}));
        assert_eq!(seven["windows"][0]["in_view"], json!(false));
        assert_eq!(seven["windows"][1]["in_view"], json!(true));
        assert_eq!(
            m["workspaces"][1]["hidden"],
            json!({"before": 0, "after": 0})
        );
        assert_eq!(m["focused"], json!(true));
        read.workspaces[1]["hasfullscreen"] = json!(true);
        let covered = model(&read, None, Numbering::default()).unwrap();
        assert_eq!(
            covered["workspaces"][4]["hidden"],
            json!({"before": 0, "after": 0})
        );
    }

    #[test]
    fn a_named_monitor_is_shown_instead_of_the_focused_one() {
        let m = model(&answers(), Some("HDMI-A-1"), Numbering::default()).unwrap();
        assert_eq!(m["active"], json!(3));
        assert!(model(&answers(), Some("DP-9"), Numbering::default()).is_none());
    }
}
