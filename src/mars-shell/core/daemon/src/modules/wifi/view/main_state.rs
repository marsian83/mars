use serde_json::{Map, Value, json};

use super::format::{band, bars, quality, rate, security};
use super::glyphs::{GLYPH_OFF, SIGNAL};
use super::order::Order;
use super::read::{Net, OFFLINE, Read, joined_states};

const UNSWITCHABLE: [&str; 3] = ["loading", "noiwd", "nodevice"];

struct NetworkList {
    title: &'static str,
    empty: Value,
    rows: Vec<Value>,
}

fn network_list(s: &Read, order: &mut Order) -> NetworkList {
    let others: Vec<&Net> = s
        .networks
        .iter()
        .filter(|n| Some(&n.path) != s.connected.as_ref() || !joined_states(&s.state))
        .collect();
    order.sort_again_if_heard_changed(&others);
    let (mut known, mut fresh): (Vec<&Net>, Vec<&Net>) =
        others.iter().partition(|n| n.known.is_some());
    known.sort_by_key(|n| order.place_of(n));
    fresh.sort_by_key(|n| order.place_of(n));
    let title = if !known.is_empty() && !fresh.is_empty() {
        "Known Networks"
    } else {
        "Networks"
    };
    let empty = match (known.is_empty() && fresh.is_empty(), s.scanning) {
        (false, _) => Value::Null,
        (true, true) => "Looking for networks…".into(),
        (true, false) => "No networks found".into(),
    };
    let known_rows = known.iter().map(|n| network_row(n, s, "known"));
    let fresh_rows = fresh.iter().map(|n| network_row(n, s, "other"));
    NetworkList {
        title,
        empty,
        rows: known_rows.chain(fresh_rows).collect(),
    }
}

pub(super) fn non_empty(diag: Option<&Map<String, Value>>) -> Option<&Map<String, Value>> {
    diag.filter(|d| !d.is_empty())
}

fn main_sub(s: &Read, net: Option<&Net>, joined: bool) -> String {
    if joined {
        return "Connected".into();
    }
    match s.state.as_str() {
        "loading" => String::new(),
        "noiwd" => "iwd isn't running".into(),
        "nodevice" => "No Wi-Fi adapter".into(),
        "off" => "Off".into(),
        "connecting" => net.map_or("Joining…".into(), |n| format!("Joining {}…", n.name)),
        "disconnecting" => "Disconnecting…".into(),
        "disconnected" => "Not connected".into(),
        "ap" => "Hotspot".into(),
        _ => net.map_or("Not connected".into(), |n| n.name.clone()),
    }
}

fn current_network(net: &Net, diag: Option<&Map<String, Value>>, dbm: Option<f64>) -> Value {
    let sub = match diag {
        Some(d) => format!(
            "{} · {}",
            band(d.get("Frequency").and_then(Value::as_i64).unwrap_or(0)),
            rate(d.get("RxBitrate").and_then(Value::as_i64))
        ),
        None => "Connected".to_string(),
    };
    json!({"id": net.path, "name": net.name, "glyph": SIGNAL[bars(dbm)], "known": net.known, "sub": sub})
}

pub(crate) fn main(
    s: &Read,
    diag: Option<&Map<String, Value>>,
    hotspot: &str,
    order: &mut Order,
) -> (Value, Vec<Value>) {
    let diag = non_empty(diag);
    let on = !OFFLINE.contains(&s.state.as_str());
    let joined_net = s
        .networks
        .iter()
        .find(|n| Some(&n.path) == s.connected.as_ref());
    let joined = joined_net.filter(|_| joined_states(&s.state));
    let joined_dbm = |n: &Net| match diag {
        Some(d) => d.get("RSSI").and_then(Value::as_f64),
        None => n.dbm,
    };
    let badge = match joined {
        Some(n) => SIGNAL[bars(joined_dbm(n))],
        None if on => SIGNAL[SIGNAL.len() - 1],
        None => GLYPH_OFF,
    };
    let current = joined.map(|n| current_network(n, diag, joined_dbm(n)));
    let lists = on && s.state != "ap";
    let list = if lists {
        network_list(s, order)
    } else {
        NetworkList {
            title: "Networks",
            empty: Value::Null,
            rows: Vec::new(),
        }
    };
    let switchable = !UNSWITCHABLE.contains(&s.state.as_str());
    let state = json!({
        "state": s.state,
        "on": on,
        "glyph": badge,
        "sub": main_sub(s, joined_net, joined.is_some()),
        "switch": on || s.state == "loading",
        "switchable": switchable,
        "current": current,
        "lists": lists,
        "more": switchable,
        "scanning": s.scanning,
        "list_title": list.title,
        "list_empty": list.empty,
        "saved": if s.known.is_empty() { "None".to_string() } else { s.known.len().to_string() },
        "hotspot": hotspot,
    });
    (state, list.rows)
}

fn network_row(n: &Net, s: &Read, group: &str) -> Value {
    let sub: Value = if s.state == "connecting" && Some(&n.path) == s.connected.as_ref() {
        "Joining…".into()
    } else if n.kind == "8021x" && n.known.is_none() {
        "Enterprise · needs setup".into()
    } else {
        Value::Null
    };
    let tooltip = match n.dbm {
        Some(d) => format!(
            "{} signal ({d:.0} dBm) · {}",
            quality(Some(d)),
            security(&n.kind)
        ),
        None => security(&n.kind),
    };
    json!({"id": n.path, "group": group, "name": n.name, "glyph": SIGNAL[bars(n.dbm)], "sub": sub,
           "lock": n.kind != "open", "tooltip": tooltip, "known": n.known,
           "connected": n.connected})
}
