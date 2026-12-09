use serde_json::{Map, Value};

use super::super::pw::Dict;
use super::route::info_of;
use super::{Kind, prop};

pub(super) fn first_non_empty<'a>(items: &[&'a str]) -> &'a str {
    items.iter().find(|s| !s.is_empty()).copied().unwrap_or("")
}

pub(super) fn icon_of(
    kind: Kind,
    p: &Dict,
    dp: &Dict,
    route: Option<&Map<String, Value>>,
) -> &'static str {
    if kind.is_app() {
        return "app";
    }
    let port = route
        .and_then(|r| {
            info_of(r)
                .get("port.type")
                .and_then(Value::as_str)
                .map(String::from)
        })
        .unwrap_or_default();
    let hint = [
        port.as_str(),
        prop(p, "device.icon_name"),
        prop(dp, "device.icon-name"),
        prop(dp, "device.form-factor"),
    ]
    .join(" ")
    .to_lowercase();
    let has = |w: &str| hint.contains(w);
    if has("headset") || has("handsfree") {
        return "headset";
    }
    if has("headphone") {
        return "headphones";
    }
    if has("hdmi") || has("video-display") || has("displayport") {
        return "hdmi";
    }
    if prop(dp, "device.api") == "bluez5" || prop(p, "device.api") == "bluez5" {
        if ["speaker", "hifi", "portable", "car"]
            .iter()
            .any(|w| has(w))
        {
            return "speaker";
        }
        return "bluetooth";
    }
    if kind == Kind::Source {
        return "mic";
    }
    if prop(dp, "device.bus") == "usb" {
        return "usb";
    }
    "speaker"
}

pub(super) fn label_of(
    kind: Kind,
    p: &Dict,
    dp: &Dict,
    route: Option<&Map<String, Value>>,
) -> String {
    let s = match kind {
        Kind::Stream | Kind::Recording => first_non_empty(&[
            prop(p, "application.name"),
            prop(p, "node.description"),
            prop(p, "node.name"),
            "App",
        ]),
        _ if prop(dp, "device.api") == "bluez5" || prop(p, "device.api") == "bluez5" => {
            first_non_empty(&[
                prop(dp, "device.alias"),
                prop(p, "node.description"),
                prop(dp, "device.description"),
                "Bluetooth",
            ])
        }
        _ if prop(dp, "device.bus") == "pci" || prop(p, "device.bus") == "pci" => {
            let desc = route
                .and_then(|r| r.get("description"))
                .and_then(Value::as_str)
                .unwrap_or("");
            first_non_empty(&[
                desc,
                prop(p, "device.profile.description"),
                prop(p, "node.nick"),
                prop(p, "node.description"),
                prop(p, "node.name"),
            ])
        }
        _ => first_non_empty(&[
            prop(p, "node.description"),
            prop(p, "node.nick"),
            prop(p, "node.name"),
        ]),
    };
    s.to_string()
}
