use std::collections::{BTreeMap, HashMap};

use jiff::Timestamp;
use serde_json::{Map, Value, json};

use super::uplink::Uplink;
use crate::util::objmgr::Objects;
use crate::util::py::{self, floordiv, modulo};

pub(super) const IWD: &str = "net.connman.iwd";
pub(crate) const DEVICE: &str = "net.connman.iwd.Device";
pub(super) const ADAPTER: &str = "net.connman.iwd.Adapter";
pub(crate) const STATION: &str = "net.connman.iwd.Station";
pub(crate) const NETWORK: &str = "net.connman.iwd.Network";
pub(super) const KNOWN: &str = "net.connman.iwd.KnownNetwork";
pub(super) const DIAG: &str = "net.connman.iwd.StationDiagnostic";
pub(super) const OFFLINE: [&str; 4] = ["off", "loading", "noiwd", "nodevice"];
const UNSWITCHABLE: [&str; 3] = ["loading", "noiwd", "nodevice"];
const SIGNAL_FLOORS_DBM: [f64; 4] = [-60.0, -67.0, -74.0, -81.0];
const BITRATE_UNITS_PER_MBPS: f64 = 10.0;
const NO_SIGNAL_DBM: f64 = -200.0;
const DEFAULT_IFNAME: &str = "wlan0";
const BAR_SIGNAL_WITHOUT_AGENT: usize = 4;
const MINUTE: i64 = 60;
const HOUR: i64 = 3600;
const DAY: i64 = 86400;

const SIGNAL: [&str; 5] = [
    "\u{F092F}",
    "\u{F091F}",
    "\u{F0922}",
    "\u{F0925}",
    "\u{F0928}",
];
const GLYPH_OFF: &str = "\u{F092E}";
const GLYPH_WAIT: &str = "\u{F092B}";
const GLYPH_HOTSPOT: &str = "\u{F0003}";
const GLYPH_WIRED: &str = "\u{F0200}";

pub(super) fn bars(dbm: Option<f64>) -> usize {
    let Some(dbm) = dbm else { return 0 };
    SIGNAL_FLOORS_DBM
        .iter()
        .position(|floor| dbm >= *floor)
        .map_or(0, |weaker_floors| SIGNAL_FLOORS_DBM.len() - weaker_floors)
}

pub(super) fn quality(dbm: Option<f64>) -> &'static str {
    ["Weak", "Weak", "Fair", "Good", "Excellent"][bars(dbm)]
}

pub(super) fn band(mhz: i64) -> &'static str {
    if mhz < 3000 {
        "2.4 GHz"
    } else if mhz < 5925 {
        "5 GHz"
    } else {
        "6 GHz"
    }
}

pub(super) fn rate(units: Option<i64>) -> String {
    let Some(units) = units.filter(|u| *u != 0) else {
        return "—".into();
    };
    let mbps = units as f64 / BITRATE_UNITS_PER_MBPS;
    if mbps >= 1000.0 {
        format!("{:.1} Gb/s", mbps / 1000.0)
    } else {
        format!("{mbps:.0} Mb/s")
    }
}

pub(super) fn duration(seconds: i64) -> String {
    if seconds < MINUTE {
        format!("{seconds} s")
    } else if seconds < HOUR {
        format!("{} min", floordiv(seconds, MINUTE))
    } else if seconds < DAY {
        format!(
            "{} h {} min",
            floordiv(seconds, HOUR),
            modulo(floordiv(seconds, MINUTE), 60)
        )
    } else {
        format!(
            "{} d {} h",
            floordiv(seconds, DAY),
            modulo(floordiv(seconds, HOUR), 24)
        )
    }
}

fn joined_ms(iso: Option<&str>) -> Option<i64> {
    let iso = iso.filter(|s| !s.is_empty())?;
    let then = iso.replace('Z', "+00:00").parse::<Timestamp>().ok()?;
    Some(then.as_millisecond())
}

pub(super) fn security(kind: &str) -> String {
    match kind {
        "open" => "None",
        "psk" => "WPA Personal",
        "8021x" => "Enterprise",
        "wep" => "WEP",
        "hotspot" => "Passpoint",
        other => other,
    }
    .to_string()
}

fn prop<'a>(objs: &'a Objects, path: &str, iface: &str, name: &str) -> Option<&'a Value> {
    objs.get(path)?
        .get(iface)?
        .get(name)
        .filter(|v| !v.is_null())
}

fn s_of(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(String::from)
}

fn b_of(v: Option<&Value>, d: bool) -> bool {
    v.and_then(Value::as_bool).unwrap_or(d)
}

fn objects<'a>(objs: &'a Objects, iface: &str) -> Vec<(&'a String, &'a Map<String, Value>)> {
    objs.iter()
        .filter_map(|(p, i)| i.get(iface).map(|m| (p, m)))
        .collect()
}

#[derive(Clone, Debug)]
pub(crate) struct Net {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub known: Option<String>,
    pub dbm: Option<f64>,
    pub connected: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Known {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub hidden: bool,
    pub auto: bool,
    pub last: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct Read {
    pub state: String,
    pub device: Option<String>,
    pub adapter: Option<String>,
    pub adapter_on: bool,
    pub ifname: String,
    pub scanning: bool,
    pub connected: Option<String>,
    pub networks: Vec<Net>,
    pub known: Vec<Known>,
}

pub(crate) fn read(objs: Option<&Objects>, signals: &BTreeMap<String, f64>) -> Read {
    let mut s = Read {
        state: "noiwd".into(),
        device: None,
        adapter: None,
        adapter_on: true,
        ifname: DEFAULT_IFNAME.into(),
        scanning: false,
        connected: None,
        networks: vec![],
        known: vec![],
    };
    let Some(objs) = objs else { return s };
    let devices = objects(objs, DEVICE);
    let Some((dpath, dev)) = devices.first() else {
        s.state = "nodevice".into();
        return s;
    };
    s.device = Some((*dpath).clone());
    s.ifname = s_of(dev.get("Name")).unwrap_or_else(|| DEFAULT_IFNAME.into());
    let powered = b_of(dev.get("Powered"), false);
    let mode = s_of(dev.get("Mode"));
    let adapter = s_of(dev.get("Adapter"));
    let adapter_on = adapter
        .as_deref()
        .is_none_or(|a| b_of(prop(objs, a, ADAPTER, "Powered"), true));
    s.adapter = adapter;
    s.adapter_on = adapter_on;
    let st = |n: &str| prop(objs, dpath, STATION, n);
    s.state = if powered && adapter_on {
        s_of(st("State")).or(mode).unwrap_or_else(|| "off".into())
    } else {
        "off".into()
    };
    s.scanning = b_of(st("Scanning"), false);
    s.connected = s_of(st("ConnectedNetwork"));
    for (path, n) in objects(objs, NETWORK) {
        if s_of(n.get("Device")).as_deref() != Some(dpath.as_str()) {
            continue;
        }
        s.networks.push(Net {
            path: path.clone(),
            name: s_of(n.get("Name")).unwrap_or_default(),
            kind: s_of(n.get("Type")).unwrap_or_default(),
            known: s_of(n.get("KnownNetwork")),
            dbm: signals.get(path).copied(),
            connected: b_of(n.get("Connected"), false),
        });
    }
    for (path, k) in objects(objs, KNOWN) {
        s.known.push(Known {
            path: path.clone(),
            name: s_of(k.get("Name")).unwrap_or_default(),
            kind: s_of(k.get("Type")).unwrap_or_default(),
            hidden: b_of(k.get("Hidden"), false),
            auto: b_of(k.get("AutoConnect"), true),
            last: s_of(k.get("LastConnectedTime")),
        });
    }
    s
}

pub(super) fn joined_states(state: &str) -> bool {
    state == "connected" || state == "roaming"
}

#[derive(PartialEq, Eq)]
struct HeardNetworks {
    all: Vec<String>,
    with_level: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Order {
    heard: Option<HeardNetworks>,
    place: BTreeMap<String, usize>,
}

impl Order {
    fn place_of(&self, net: &Net) -> usize {
        self.place.get(&net.path).copied().unwrap_or(usize::MAX)
    }

    fn sort_again_if_heard_changed(&mut self, others: &[&Net]) {
        let mut all: Vec<String> = others.iter().map(|n| n.path.clone()).collect();
        let mut with_level: Vec<String> = others
            .iter()
            .filter(|n| n.dbm.is_some())
            .map(|n| n.path.clone())
            .collect();
        all.sort_unstable();
        with_level.sort_unstable();
        let heard = HeardNetworks { all, with_level };
        if self.heard.as_ref() == Some(&heard) {
            return;
        }
        self.heard = Some(heard);
        let mut strongest_first = others.to_vec();
        strongest_first.sort_by(|a, b| {
            b.dbm
                .unwrap_or(NO_SIGNAL_DBM)
                .total_cmp(&a.dbm.unwrap_or(NO_SIGNAL_DBM))
        });
        self.place = strongest_first
            .iter()
            .enumerate()
            .map(|(place, n)| (n.path.clone(), place))
            .collect();
    }
}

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

fn non_empty(diag: Option<&Map<String, Value>>) -> Option<&Map<String, Value>> {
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

pub(super) fn link(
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

pub(super) fn saved(s: &Read) -> Vec<Value> {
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

pub(super) fn hotspot_summary(state: &Map<String, Value>, clients: usize) -> String {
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

pub(crate) fn bar(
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

#[cfg(test)]
mod tests;
