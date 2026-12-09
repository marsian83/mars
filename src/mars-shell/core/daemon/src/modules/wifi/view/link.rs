use serde_json::{Map, Value, json};

use super::format::{band, duration, quality, rate, security};
use super::main_state::non_empty;
use super::read::{Net, Read, joined_states};
use crate::util::py;

pub(crate) fn link(
    s: &Read,
    diag: Option<&Map<String, Value>>,
    info: &Map<String, Value>,
) -> Value {
    let net = s
        .networks
        .iter()
        .find(|n| Some(&n.path) == s.connected.as_ref());
    let Some(n) = net.filter(|_| joined_states(&s.state)) else {
        return json!({"joined": false});
    };
    let diag = non_empty(diag);
    let rssi = match diag {
        Some(d) => d.get("RSSI").and_then(Value::as_f64),
        None => n.dbm,
    };
    let mut v = json!({
        "joined": true, "id": n.path, "name": n.name,
        "signal": rssi.map_or("—".to_string(), |r| format!("{} · {r:.0} dBm", quality(Some(r)))),
    });
    if let Some(d) = diag {
        add_diagnostics(&mut v, d, n);
    }
    for key in ["ip4", "ip6", "router", "dns"] {
        let address = info
            .get(key)
            .and_then(Value::as_str)
            .filter(|x| !x.is_empty());
        v[key] = address.unwrap_or("—").into();
    }
    v["live"] = json!({
        "address": info.get("ip4").and_then(Value::as_str).unwrap_or_default(),
        "mask": info.get("mask").and_then(Value::as_str).unwrap_or_default(),
        "router": info.get("router").and_then(Value::as_str).unwrap_or_default(),
        "servers": live_servers(info.get("dns_servers")),
    });
    v["ip6_shown"] = info
        .get("ip6")
        .and_then(Value::as_str)
        .is_some_and(|x| !x.is_empty())
        .into();
    v
}

fn live_servers(servers: Option<&Value>) -> Vec<&str> {
    servers
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(plain_address)
        .collect()
}

fn plain_address(server: &str) -> &str {
    let without_name = server
        .split_once('#')
        .map_or(server, |(address, _)| address);
    without_name
        .split_once('%')
        .map_or(without_name, |(address, _)| address)
}

fn add_diagnostics(v: &mut Value, d: &Map<String, Value>, n: &Net) {
    let channel = d.get("Channel").map_or("?".to_string(), py::stringify);
    v["band"] = format!(
        "{} · Channel {channel}",
        band(d.get("Frequency").and_then(Value::as_i64).unwrap_or(0))
    )
    .into();
    v["speed"] = format!(
        "↓ {}   ↑ {}",
        rate(d.get("RxBitrate").and_then(Value::as_i64)),
        rate(d.get("TxBitrate").and_then(Value::as_i64))
    )
    .into();
    v["security"] = d
        .get("Security")
        .and_then(Value::as_str)
        .map_or_else(|| security(&n.kind), String::from)
        .into();
    v["time"] = d
        .get("ConnectedTime")
        .and_then(Value::as_i64)
        .map_or("—".to_string(), duration)
        .into();
    v["bssid"] = d
        .get("ConnectedBss")
        .and_then(Value::as_str)
        .unwrap_or("—")
        .to_uppercase()
        .into();
}
