use std::collections::HashMap;

use serde_json::{Value, json};

use super::glyphs::{GLYPH_HOTSPOT, GLYPH_OFF, GLYPH_WAIT, GLYPH_WIRED, SIGNAL};
use super::read::{DEVICE, NETWORK, STATION, b_of, prop, s_of};
use crate::modules::wifi::uplink::Uplink;
use crate::util::objmgr::Objects;

const BAR_SIGNAL_WITHOUT_AGENT: usize = 4;

#[must_use]
#[expect(
    clippy::implicit_hasher,
    reason = "the bars are the runner's own map, always the std one"
)]
pub fn bar(
    objs: Option<&Objects>,
    hotspot_on: bool,
    bars_by_station: &HashMap<String, usize>,
    uplink: Uplink,
) -> Value {
    let first = |iface: &str| {
        objs.and_then(|o| {
            o.iter()
                .find_map(|(p, i)| i.get(iface).map(|m| (p.clone(), m.clone())))
        })
    };
    let station = first(STATION);
    let device = first(DEVICE);
    let (kind, name) = match (&device, &station) {
        (Some((_, d)), Some((_, st))) if b_of(d.get("Powered"), false) => {
            let state = s_of(st.get("State")).unwrap_or_else(|| "disconnected".into());
            let kind = match state.as_str() {
                "connected" | "roaming" => "connected",
                "connecting" => "connecting",
                _ => "disconnected",
            };
            let name = s_of(st.get("ConnectedNetwork"))
                .and_then(|n| {
                    objs.and_then(|o| prop(o, &n, NETWORK, "Name"))
                        .and_then(Value::as_str)
                        .map(String::from)
                })
                .unwrap_or_default();
            (kind, name)
        }
        _ => ("off", String::new()),
    };
    let bars = if kind == "connected" {
        station
            .as_ref()
            .and_then(|(path, _)| bars_by_station.get(path))
            .copied()
            .unwrap_or(BAR_SIGNAL_WITHOUT_AGENT)
    } else {
        0
    };
    let (glyph, tip) = if hotspot_on {
        (
            GLYPH_HOTSPOT.to_string(),
            "Personal Hotspot is on".to_string(),
        )
    } else if uplink == Uplink::Cable {
        (GLYPH_WIRED.to_string(), "Ethernet".to_string())
    } else {
        match kind {
            "connected" => (
                SIGNAL[bars].to_string(),
                if name.is_empty() {
                    "Wi-Fi".into()
                } else {
                    name.clone()
                },
            ),
            "connecting" => (GLYPH_WAIT.into(), "Joining…".into()),
            "disconnected" => (SIGNAL[0].into(), "Not connected".into()),
            _ => (GLYPH_OFF.into(), "Wi-Fi is off".into()),
        }
    };
    json!({"kind": kind, "name": name, "bars": bars, "hotspot": hotspot_on, "glyph": glyph, "tooltip": tip})
}
