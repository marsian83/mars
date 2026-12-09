use jiff::Timestamp;
use serde_json::{Map, Value, json};

use super::format::security;
use super::read::{Known, Read};

fn joined_ms(iso: Option<&str>) -> Option<i64> {
    let iso = iso.filter(|s| !s.is_empty())?;
    let then = iso.replace('Z', "+00:00").parse::<Timestamp>().ok()?;
    Some(then.as_millisecond())
}

pub(crate) fn saved(s: &Read) -> Vec<Value> {
    let mut known: Vec<&Known> = s.known.iter().collect();
    known.sort_by(|a, b| {
        b.last
            .as_deref()
            .unwrap_or_default()
            .cmp(a.last.as_deref().unwrap_or_default())
    });
    known
        .iter()
        .map(|k| {
            let mut bits: Vec<String> = vec![];
            if k.hidden {
                bits.push("Hidden".into());
            }
            if !k.auto {
                bits.push("Auto-Join off".into());
            }
            let sub: Vec<String> = bits.into_iter().filter(|b| !b.is_empty()).collect();
            json!({"id": k.path, "name": k.name, "sub": sub.join(" · "), "auto": k.auto, "hidden": k.hidden,
                   "kind": format!("{}{}", security(&k.kind), if k.hidden { " · Hidden" } else { "" }),
                   "joined_at": joined_ms(k.last.as_deref())})
        })
        .collect()
}

pub(crate) fn hotspot_summary(state: &Map<String, Value>, clients: usize) -> String {
    let st = state.get("state").and_then(Value::as_str);
    if st == Some("off") {
        return "Off".into();
    }
    match st {
        Some("on") => {
            let waiting = state
                .get("pending")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            if waiting > 0 {
                format!("On · {waiting} waiting")
            } else if clients > 0 {
                format!(
                    "On · {clients} device{}",
                    if clients == 1 { "" } else { "s" }
                )
            } else {
                "On".into()
            }
        }
        Some("waiting") => "Paused".into(),
        Some("error") => "Problem".into(),
        _ => "Starting…".into(),
    }
}
