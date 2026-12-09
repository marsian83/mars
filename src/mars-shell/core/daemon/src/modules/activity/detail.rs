use std::collections::HashMap;

use serde_json::Value;

use crate::hub::Hub;

const LINKED_NOWHERE: &str = "";
const TABLET_GLYPH: &str = "tablet";
const VPN_CONNECTED: &str = "on";
const LISTENING_MODES: [&str; 2] = ["listening", "hands-free"];
const TRANSCRIBING_MODE: &str = "working";
const MODEL_OFFLINE: &str = "offline";

#[must_use]
pub(super) fn feature_details(hub: &Hub) -> HashMap<&'static str, String> {
    let topic = |name: &str| hub.get(name).unwrap_or_default();
    let details = [
        ("devices", devices(&topic("link"), &topic("link.bar"))),
        ("vpn", vpn(&topic("vpn"))),
        ("camera", camera(&topic("camera"))),
        ("dictation", dictation(&topic("dictate.pill"))),
        ("inbox", inbox(&topic("inbox.services"))),
        ("depth", depth(&topic("depth"))),
    ];
    details
        .into_iter()
        .filter_map(|(feature, detail)| Some((feature, detail?)))
        .collect()
}

fn devices(link: &Value, bar: &Value) -> Option<String> {
    let linked = link
        .get("devices")?
        .as_array()?
        .iter()
        .filter(|device| {
            device
                .get("link")
                .and_then(Value::as_str)
                .is_some_and(|how| how != LINKED_NOWHERE)
        })
        .count();
    let one_kind = match bar.get("glyph").and_then(Value::as_str) {
        Some(TABLET_GLYPH) => "tablet",
        _ => "phone",
    };
    match linked {
        0 => None,
        1 => Some(format!("1 {one_kind} connected")),
        several => Some(format!("{several} devices connected")),
    }
}

fn vpn(vpn: &Value) -> Option<String> {
    let kind = vpn.get("kind")?.as_str()?;
    let shown = if kind == VPN_CONNECTED {
        "Connected"
    } else {
        "Not connected"
    };
    Some(shown.to_string())
}

fn camera(camera: &Value) -> Option<String> {
    if !camera.get("service")?.as_bool()? {
        return Some("Not running".to_string());
    }
    if camera.get("off")?.as_bool()? {
        return Some("Off".to_string());
    }
    let live = camera
        .get("cameras")?
        .as_array()?
        .iter()
        .any(|camera| camera.get("live").and_then(Value::as_bool) == Some(true));
    Some(if live { "In use" } else { "Not in use" }.to_string())
}

fn dictation(pill: &Value) -> Option<String> {
    let mode = pill.get("mode")?.as_str()?;
    if LISTENING_MODES.contains(&mode) {
        return Some("Listening".to_string());
    }
    (mode == TRANSCRIBING_MODE).then(|| "Transcribing".to_string())
}

fn inbox(services: &Value) -> Option<String> {
    match services.as_array()?.len() {
        0 => None,
        1 => Some("1 account".to_string()),
        accounts => Some(format!("{accounts} accounts")),
    }
}

fn depth(depth: &Value) -> Option<String> {
    let model = depth.get("model")?.as_str()?;
    (model == MODEL_OFFLINE).then(|| "Connection needed".to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn devices_count_only_the_linked_ones_and_name_a_lone_tablet() {
        let link = |links: &[&str]| json!({"devices": links.iter().map(|link| json!({"link": link})).collect::<Vec<_>>()});
        let phone = json!({"glyph": "phone"});
        let tablet = json!({"glyph": "tablet"});
        assert_eq!(
            devices(&link(&["", "wifi"]), &phone).as_deref(),
            Some("1 phone connected")
        );
        assert_eq!(
            devices(&link(&["cable"]), &tablet).as_deref(),
            Some("1 tablet connected")
        );
        assert_eq!(
            devices(&link(&["cable", "wifi"]), &json!({"glyph": "devices"})).as_deref(),
            Some("2 devices connected")
        );
        assert_eq!(devices(&link(&[""]), &Value::Null), None);
        assert_eq!(devices(&Value::Null, &Value::Null), None);
    }

    #[test]
    fn services_read_from_their_topics() {
        assert_eq!(vpn(&json!({"kind": "on"})).as_deref(), Some("Connected"));
        assert_eq!(
            vpn(&json!({"kind": "connecting"})).as_deref(),
            Some("Not connected")
        );
        assert_eq!(vpn(&Value::Null), None);
        let cameras = |off: bool, live: bool| json!({"service": true, "off": off, "cameras": [{"live": false}, {"live": live}]});
        assert_eq!(camera(&cameras(false, true)).as_deref(), Some("In use"));
        assert_eq!(
            camera(&cameras(false, false)).as_deref(),
            Some("Not in use")
        );
        assert_eq!(camera(&cameras(true, false)).as_deref(), Some("Off"));
        assert_eq!(
            camera(&json!({"service": false, "off": false, "cameras": []})).as_deref(),
            Some("Not running")
        );
        assert_eq!(camera(&Value::Null), None);
        assert_eq!(
            dictation(&json!({"mode": "hands-free"})).as_deref(),
            Some("Listening")
        );
        assert_eq!(
            dictation(&json!({"mode": "working"})).as_deref(),
            Some("Transcribing")
        );
        assert_eq!(dictation(&json!({"mode": null})), None);
        assert_eq!(inbox(&json!([{}, {}, {}])).as_deref(), Some("3 accounts"));
        assert_eq!(inbox(&json!([])), None);
        assert_eq!(
            depth(&json!({"model": "offline"})).as_deref(),
            Some("Connection needed")
        );
        assert_eq!(depth(&json!({"model": "downloading"})), None);
        assert_eq!(depth(&Value::Null), None);
    }
}
