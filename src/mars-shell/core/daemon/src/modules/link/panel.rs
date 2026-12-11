use std::cmp::Reverse;
use std::collections::HashMap;

use serde_json::{Value, json};

use super::device_kind;
use super::devices::Device;
use super::info::Info;

pub(super) const DEVICES_TOPIC: &str = "link.devices";
pub(super) const LENSES_TOPIC: &str = "link.lenses";
const APP_TOO_OLD: &str = "app";
const NO_ROUTE: &str = "route";
const CONTROLS: [&str; 5] = ["sound", "webcam", "microphone", "pointer", "extend"];
const CAMERA_WITHHELD: &str = "withheld";

pub(super) type CameraRow = (String, String, String, String, Vec<String>);

pub(super) struct Seen<'a> {
    pub devices: &'a [Device],
    pub info: &'a HashMap<String, Info>,
    pub arrangement: &'a Value,
    pub speakers_on: &'a [String],
    pub cameras_withheld: Option<&'a [String]>,
    pub microphone: &'a str,
    pub used: &'a HashMap<String, u64>,
    pub warn_at: i64,
}

impl Seen<'_> {
    fn info_of(&self, device: &Device) -> Info {
        self.info.get(&device.key).cloned().unwrap_or_default()
    }

    fn last_linked(&self, device: &Device) -> Option<u64> {
        self.info.get(&device.key).and_then(Info::last_linked)
    }
}

pub(super) fn lenses_json(rows: &[CameraRow]) -> Value {
    rows.iter()
        .filter(|(_, state, ..)| state != CAMERA_WITHHELD)
        .map(|(key, _, _, lens, lenses)| (key.clone(), json!({"lens": lens, "lenses": lenses})))
        .collect()
}

pub(super) fn withheld_cameras(rows: Vec<CameraRow>) -> Vec<String> {
    rows.into_iter()
        .filter(|(_, state, ..)| state == CAMERA_WITHHELD)
        .map(|(key, ..)| key)
        .collect()
}

pub(super) fn devices_json(seen: &Seen<'_>) -> Vec<Value> {
    let (mut reachable, mut away): (Vec<&Device>, Vec<&Device>) =
        seen.devices.iter().partition(|d| d.is_linked());
    reachable
        .sort_by_key(|device| Reverse(seen.used.get(&device.key).copied().unwrap_or_default()));
    away.sort_by_key(|device| Reverse(seen.last_linked(device)));
    let reachable = reachable
        .into_iter()
        .map(|device| reachable_json(seen, device));
    let away = away.into_iter().map(|device| away_json(seen, device));
    reachable.chain(away).collect()
}

fn pictured_json(seen: &Seen<'_>, device: &Device, info: &Info) -> Value {
    let drawn = device_kind::drawn(seen.arrangement, &device.key);
    let mut shown = device.json();
    info.fill(&mut shown, seen.warn_at);
    shown["reachable"] = json!(device.is_linked());
    shown["seen"] = json!(seen.last_linked(device));
    shown["screen"] = drawn.map_or(Value::Null, |d| d["screen"].clone());
    shown["face"] = drawn.map_or(Value::Null, |d| d["face"].clone());
    shown
}

fn away_json(seen: &Seen<'_>, device: &Device) -> Value {
    pictured_json(seen, device, &Info::default())
}

fn reachable_json(seen: &Seen<'_>, device: &Device) -> Value {
    let info = seen.info_of(device);
    let arranged = device_kind::arranged(seen.arrangement, &device.key);
    let blocked = blocked(&info, arranged);
    let mut shown = pictured_json(seen, device, &info);
    for (field, value) in [
        ("extend", extend(arranged, &blocked)),
        ("sound", json!(seen.speakers_on.contains(&device.key))),
        ("webcam", json!(offers_camera(seen, device))),
        ("microphone", json!(seen.microphone == device.key)),
        (
            "pointer",
            json!(arranged.is_some_and(|a| a["pointer"] == true)),
        ),
        ("used", json!(seen.used.get(&device.key))),
        ("blocked", blocked),
    ] {
        shown[field] = value;
    }
    shown
}

fn offers_camera(seen: &Seen<'_>, device: &Device) -> bool {
    seen.cameras_withheld
        .is_some_and(|withheld| !withheld.contains(&device.key))
}

fn blocked(info: &Info, arranged: Option<&Value>) -> Value {
    let told_no_screen = display_of(arranged).is_none();
    let no_route = arranged.is_some_and(|a| a["pointer_able"] == false);
    let blocked: serde_json::Map<String, Value> = CONTROLS
        .into_iter()
        .map(|control| {
            let cannot = info.app_cannot(control)
                || (control == "extend" && told_no_screen)
                || (control == "pointer" && arranged.is_none());
            let reason = if cannot {
                Some(APP_TOO_OLD)
            } else {
                (control == "pointer" && no_route).then_some(NO_ROUTE)
            };
            (control.to_string(), json!(reason))
        })
        .collect();
    Value::Object(blocked)
}

fn display_of(arranged: Option<&Value>) -> Option<&Value> {
    arranged.map(|a| &a["display"]).filter(|d| d.is_object())
}

fn extend(arranged: Option<&Value>, blocked: &Value) -> Value {
    let able = blocked["extend"].is_null();
    let state = display_of(arranged)
        .and_then(|display| display["state"].as_str())
        .unwrap_or("off");
    json!({"able": able, "on": state != "off", "state": state})
}

#[cfg(test)]
mod tests {
    use super::super::devices;
    use super::super::pairing::Asking;
    use super::*;
    use crate::modules::arrangement::device_screen::{ScreenRow, screen_json};
    use crate::util::charge::Levels;
    use zbus::zvariant::OwnedValue;

    fn linked() -> Vec<Device> {
        devices::listed(vec![
            (
                "tab".into(),
                "Tab".into(),
                "wifi".into(),
                String::new(),
                true,
            ),
            (
                "phone".into(),
                "Phone".into(),
                "cable".into(),
                String::new(),
                true,
            ),
            (
                "away".into(),
                "Away".into(),
                String::new(),
                String::new(),
                true,
            ),
        ])
    }

    fn shown_with(
        arrangement: &Value,
        used: &HashMap<String, u64>,
        info: &HashMap<String, Info>,
    ) -> Vec<Value> {
        shown_seeing(arrangement, used, info, Some(&["tab".to_string()][..]))
    }

    fn shown_seeing(
        arrangement: &Value,
        used: &HashMap<String, u64>,
        info: &HashMap<String, Info>,
        cameras_withheld: Option<&[String]>,
    ) -> Vec<Value> {
        let devices = linked();
        devices_json(&Seen {
            devices: &devices,
            info,
            arrangement,
            speakers_on: &["tab".to_string()],
            cameras_withheld,
            microphone: "",
            used,
            warn_at: Levels::default().warn_at,
        })
    }

    fn shown(arrangement: &Value, used: &HashMap<String, u64>) -> Vec<Value> {
        shown_with(arrangement, used, &HashMap::new())
    }

    fn info_row(fields: &[(&str, zbus::zvariant::Value<'static>)]) -> Info {
        let fields: HashMap<String, OwnedValue> = fields
            .iter()
            .map(|(name, value)| {
                let value = OwnedValue::try_from(value.try_clone().unwrap()).unwrap();
                ((*name).to_string(), value)
            })
            .collect();
        Info::from_fields(&fields)
    }

    #[test]
    fn a_camera_is_withheld_only_when_its_row_says_so() {
        let row = |key: &str, state: &str| {
            let lenses = vec!["back".to_string()];
            (
                key.into(),
                state.into(),
                String::new(),
                "back".into(),
                lenses,
            )
        };
        let rows = vec![
            row("tab", "withheld"),
            row("phone", "on"),
            row("old", "off"),
        ];
        assert_eq!(withheld_cameras(rows), ["tab"]);
    }

    #[test]
    fn a_camera_is_off_until_the_service_answers_and_on_without_a_row() {
        let webcams = |withheld: Option<&[String]>| -> Vec<Value> {
            let shown = shown_seeing(&json!({}), &HashMap::new(), &HashMap::new(), withheld);
            ["phone", "tab"]
                .iter()
                .map(|key| shown.iter().find(|d| d["key"] == *key).unwrap()["webcam"].clone())
                .collect()
        };
        assert_eq!(webcams(None), [json!(false), json!(false)]);
        assert_eq!(webcams(Some(&[][..])), [json!(true), json!(true)]);
        let withheld = ["phone".to_string()];
        assert_eq!(webcams(Some(&withheld[..])), [json!(false), json!(true)]);
    }

    #[test]
    fn linked_devices_come_first_last_used_first_then_the_ones_out_of_reach() {
        let used = HashMap::from([("tab".to_string(), 1_800_000_000)]);
        let keys: Vec<Value> = shown(&json!({}), &used)
            .iter()
            .map(|d| d["key"].clone())
            .collect();
        assert_eq!(keys, [json!("tab"), json!("phone"), json!("away")]);
    }

    #[test]
    fn a_device_out_of_reach_shows_when_it_was_last_seen_and_no_controls() {
        let info = HashMap::from([(
            "away".to_string(),
            info_row(&[
                ("lastLinked", 1_700_000_000_u64.into()),
                ("battery", 30_u32.into()),
                ("model", "SM-X820".into()),
            ]),
        )]);
        let away = shown_with(&json!({}), &HashMap::new(), &info)[2].clone();
        assert_eq!(
            (&away["reachable"], &away["seen"], &away["link"]),
            (&json!(false), &json!(1_700_000_000), &json!(""))
        );
        assert_eq!(
            (&away["battery"], &away["model"]),
            (&Value::Null, &json!(""))
        );
        for tile in ["sound", "pointer", "extend", "blocked"] {
            assert!(away.get(tile).is_none(), "{tile} is a tile's");
        }
    }

    #[test]
    fn what_the_app_cannot_do_is_blocked_and_the_pointer_is_the_arrangements() {
        let arrangement = json!({"devices": [
            {"id": "tab", "display": {"able": true, "state": "off", "detail": ""}, "pointer": false},
            {"id": "phone", "display": {"able": false, "state": "off", "detail": ""}, "pointer": true},
        ]});
        let info = HashMap::from([(
            "tab".to_string(),
            info_row(&[(
                "unable",
                zbus::zvariant::Value::from(vec!["extend".to_string(), "webcam".to_string()]),
            )]),
        )]);
        let devices = shown_with(&arrangement, &HashMap::new(), &info);
        let tab = &devices[1];
        assert_eq!(
            tab["blocked"],
            json!({"sound": null, "webcam": "app", "microphone": null, "pointer": null,
                   "extend": "app"})
        );
        assert_eq!(tab["extend"]["able"], false);
        assert_eq!(
            (&tab["pointer"], &devices[0]["pointer"]),
            (&json!(false), &json!(true))
        );
        assert_eq!(devices[0]["reachable"], true);
    }

    #[test]
    fn a_device_the_pointer_has_no_way_to_is_blocked_for_the_pointer() {
        let arrangement = json!({"devices": [
            {"id": "tab", "pointer_able": false},
            {"id": "phone", "pointer_able": true},
        ]});
        let devices = shown_with(&arrangement, &HashMap::new(), &HashMap::new());
        let pointer_block = |key: &str| {
            devices.iter().find(|d| d["key"] == key).unwrap()["blocked"]["pointer"].clone()
        };
        assert_eq!(
            (pointer_block("tab"), pointer_block("phone")),
            (json!("route"), Value::Null)
        );
    }

    fn turned_phone() -> ScreenRow {
        (
            950,
            436,
            90,
            159.0,
            73.0,
            vec![32, 32, 32, 32],
            vec![(908, 205, 950, 231)],
            vec![],
        )
    }

    #[test]
    fn the_arrangement_gives_screen_face_and_how_it_is_linked() {
        let arrangement = json!({"devices": [{
            "id": "tab", "width": 1280, "height": 800, "link": "wifi",
            "screen": screen_json(turned_phone()),
            "face": {"colours": ["#112233"], "picture": "/f.jpg"},
            "display": {"able": true, "state": "starting", "detail": ""},
        }]});
        let devices = shown(&arrangement, &HashMap::new());
        let tab = &devices[1];
        assert_eq!(tab["link"], "wifi");
        assert_eq!(tab["face"]["picture"], "/f.jpg");
        assert_eq!(
            tab["extend"],
            json!({"able": true, "on": true, "state": "starting"})
        );
        assert_eq!(
            (tab["sound"].clone(), tab["webcam"].clone()),
            (json!(true), json!(false))
        );
        let phone = &devices[0];
        assert_eq!(phone["link"], "cable");
        assert_eq!(
            (phone["screen"].clone(), phone["face"].clone()),
            (Value::Null, Value::Null)
        );
        assert_eq!(
            phone["extend"],
            json!({"able": false, "on": false, "state": "off"})
        );
        assert_eq!(phone["webcam"], true);
        assert_eq!(phone["used"], Value::Null);
    }

    #[test]
    fn a_turned_device_is_the_same_screen_record_in_pairing_and_in_the_panel() {
        let record = screen_json(turned_phone()).expect("a screen with a size");
        assert_eq!(
            (record["width"].clone(), record["height"].clone()),
            (json!(950), json!(436))
        );
        assert_eq!(record["rotation"], 90);
        assert_eq!(record["shape"]["cutouts"][0]["x"], 908.0 / 950.0);
        let arrangement = json!({"devices": [{"id": "tab", "screen": record}]});
        let in_panel = shown(&arrangement, &HashMap::new())[1]["screen"].clone();
        let asking = Asking::new("Tab".into(), String::new(), turned_phone());
        let in_pairing = asking.json()["screen"].clone();
        assert_eq!(in_panel, record);
        assert_eq!(in_pairing, record);
    }

    #[test]
    fn a_device_the_picture_does_not_hold_is_drawn_from_its_last_known_screen_and_face() {
        let record = screen_json(turned_phone()).expect("a screen with a size");
        let face = json!({"colours": ["#445566"], "picture": ""});
        let arrangement = json!({"devices": [], "paired": [
            {"id": "phone", "screen": record, "face": face},
        ]});
        let phone = shown(&arrangement, &HashMap::new())[0].clone();
        assert_eq!((&phone["screen"], &phone["face"]), (&record, &face));
        assert_eq!(phone["extend"]["able"], false);
    }
}
