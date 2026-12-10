use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::modules::media::unicode::casefold;
use crate::util::charge;
use crate::util::objmgr::Objects;
use crate::util::py;

pub(super) const BLUEZ: &str = "org.bluez";
pub const ADAPTER: &str = "org.bluez.Adapter1";
pub const DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";

const GLYPH_ON: &str = "\u{F00AF}";
const GLYPH_OFF: &str = "\u{F00B2}";
const GLYPH_CONNECTED: &str = "\u{F00B1}";
const GLYPH_DEVICE: &str = "\u{F00AF}";
const BAR_ON: &str = "\u{F294}";
const NO_SIGNAL_RSSI: f64 = -999.0;

const UNAVAILABLE_NOBLUEZ: &str = "The Bluetooth service (bluetoothd) isn't running.";
const UNAVAILABLE_NOADAPTER: &str =
    "This computer has no Bluetooth adapter, or it's switched off in the firmware.";

fn icon_info(icon: Option<&str>) -> (&'static str, &'static str) {
    match icon.unwrap_or("") {
        "audio-headphones" => ("Headphones", "\u{F02CB}"),
        "audio-headset" => ("Headset", "\u{F02CE}"),
        "audio-card" => ("Speaker", "\u{F04C3}"),
        "phone" => ("Phone", "\u{F011C}"),
        "modem" => ("Modem", "\u{F011C}"),
        "computer" => ("Computer", "\u{F0322}"),
        "input-keyboard" => ("Keyboard", "\u{F030C}"),
        "input-mouse" => ("Mouse", "\u{F037D}"),
        "input-tablet" => ("Tablet", "\u{F04F7}"),
        "input-gaming" => ("Game Controller", "\u{F0297}"),
        "printer" => ("Printer", "\u{F042A}"),
        "camera-photo" | "camera-video" => ("Camera", "\u{F0100}"),
        "video-display" => ("Display", "\u{F0379}"),
        "network-wireless" => ("Network", GLYPH_DEVICE),
        "multimedia-player" => ("Media Player", "\u{F04C3}"),
        _ => ("Bluetooth Device", GLYPH_DEVICE),
    }
}

#[must_use]
pub fn paired(objs: Option<&Objects>) -> Value {
    let Some(objs) = objs else {
        return json!({"available": false, "powered": false, "devices": []});
    };
    let Some((_, adapter)) = objs
        .iter()
        .find_map(|(p, i)| i.get(ADAPTER).map(|a| (p, a)))
    else {
        return json!({"available": false, "powered": false, "devices": []});
    };
    let devices: Vec<Value> = objs
        .iter()
        .filter_map(|(path, i)| i.get(DEVICE).map(|d| (path, d)))
        .filter(|(_, d)| py::truthy_opt(d.get("Paired")))
        .map(|(path, d)| {
            let name = alias_or_name(d).unwrap_or_else(|| "Device".into());
            json!({"id": path, "name": name, "kind": icon_info(s_of(d.get("Icon")).as_deref()).0, "connected": py::truthy_opt(d.get("Connected"))})
        })
        .collect();
    json!({"available": true, "powered": py::truthy_opt(adapter.get("Powered")), "devices": devices})
}

fn s_of(v: Option<&Value>) -> Option<String> {
    v.filter(|v| !v.is_null()).map(|v| match v {
        Value::String(s) => s.clone(),
        other => py::stringify(other),
    })
}

fn alias_or_name(device: &Map<String, Value>) -> Option<String> {
    [device.get("Alias"), device.get("Name")]
        .into_iter()
        .find(|v| py::truthy_opt(*v))
        .and_then(s_of)
}

#[derive(Clone, Debug)]
pub(crate) struct Dev {
    pub path: String,
    pub name: String,
    pub address: String,
    pub icon: Option<String>,
    pub paired: bool,
    pub connected: bool,
    pub listed_when_found: bool,
    pub rssi: Option<f64>,
    pub battery: Option<i64>,
}

pub(crate) struct Read {
    pub state: String,
    pub adapter: Option<String>,
    pub discovering: bool,
    pub devices: Vec<Dev>,
}

pub(super) fn read(objs: Option<&Objects>) -> Read {
    let mut s = Read {
        state: "nobluez".into(),
        adapter: None,
        discovering: false,
        devices: vec![],
    };
    let Some(objs) = objs else { return s };
    let adapters: Vec<(&String, &Map<String, Value>)> = objs
        .iter()
        .filter_map(|(p, i)| i.get(ADAPTER).map(|a| (p, a)))
        .collect();
    if adapters.is_empty() {
        s.state = "noadapter".into();
        return s;
    }
    let (apath, a) = adapters
        .iter()
        .find(|(_, a)| py::truthy_opt(a.get("Powered")))
        .copied()
        .unwrap_or(adapters[0]);
    let power = s_of(a.get("PowerState")).unwrap_or_else(|| {
        if py::truthy_opt(a.get("Powered")) {
            "on".into()
        } else {
            "off".into()
        }
    });
    s.state = match power.as_str() {
        "on" => "on",
        "off-blocked" => "blocked",
        "off-enabling" => "turning-on",
        "on-disabling" => "turning-off",
        _ => "off",
    }
    .into();
    s.discovering = py::truthy_opt(a.get("Discovering"));
    s.adapter = Some(apath.clone());
    for (path, ifaces) in objs {
        let Some(d) = ifaces.get(DEVICE) else {
            continue;
        };
        if s_of(d.get("Adapter")).as_deref() == Some(apath.as_str()) {
            s.devices.push(device_of(path, d, ifaces.get(BATTERY)));
        }
    }
    s
}

fn device_of(path: &str, d: &Map<String, Value>, battery: Option<&Map<String, Value>>) -> Dev {
    let named = d.get("Name").is_some_and(|v| !v.is_null());
    Dev {
        path: path.to_string(),
        name: alias_or_name(d)
            .unwrap_or_else(|| s_of(d.get("Address")).unwrap_or_else(|| "?".into())),
        address: s_of(d.get("Address")).unwrap_or_default(),
        icon: s_of(d.get("Icon")),
        paired: py::truthy_opt(d.get("Paired")) || py::truthy_opt(d.get("Bonded")),
        connected: py::truthy_opt(d.get("Connected")),
        listed_when_found: named && !py::truthy_opt(d.get("Blocked")),
        rssi: d.get("RSSI").and_then(Value::as_f64),
        battery: battery
            .and_then(|b| b.get("Percentage"))
            .and_then(Value::as_i64),
    }
}

#[derive(Default)]
pub(super) struct Order(Vec<String>);

impl Order {
    fn others<'d>(&mut self, s: &'d Read) -> Vec<&'d Dev> {
        let found: BTreeMap<&str, &Dev> = s
            .devices
            .iter()
            .filter(|d| !d.paired && d.listed_when_found)
            .map(|d| (d.path.as_str(), d))
            .collect();
        let mut have: Vec<&str> = found.keys().copied().collect();
        let mut was: Vec<&str> = self.0.iter().map(String::as_str).collect();
        have.sort_unstable();
        was.sort_unstable();
        if have != was {
            let mut nearest_first: Vec<&Dev> = s
                .devices
                .iter()
                .filter(|d| found.contains_key(d.path.as_str()))
                .collect();
            nearest_first.sort_by(|a, b| {
                b.rssi
                    .unwrap_or(NO_SIGNAL_RSSI)
                    .total_cmp(&a.rssi.unwrap_or(NO_SIGNAL_RSSI))
            });
            self.0 = nearest_first.iter().map(|d| d.path.clone()).collect();
        }
        self.0
            .iter()
            .filter_map(|p| found.get(p.as_str()).copied())
            .collect()
    }
}

fn mine(s: &Read) -> Vec<&Dev> {
    let mut mine: Vec<&Dev> = s.devices.iter().filter(|d| d.paired).collect();
    mine.sort_by_key(|d| (!d.connected, casefold(&d.name)));
    mine
}

pub(super) fn main(s: &Read, order: &mut Order, warn_at: i64) -> (Value, Vec<Value>) {
    let on = s.state == "on";
    let unavailable = match s.state.as_str() {
        "nobluez" => Some(UNAVAILABLE_NOBLUEZ),
        "noadapter" => Some(UNAVAILABLE_NOADAPTER),
        _ => None,
    };
    let connected = s.devices.iter().any(|d| d.connected);
    let sub = match s.state.as_str() {
        "loading" => "",
        "on" => "On",
        "blocked" => "Off · Airplane mode",
        "turning-on" => "Turning on…",
        "turning-off" => "Turning off…",
        _ if unavailable.is_some() => "Unavailable",
        _ => "Off",
    };
    let mut rows = Vec::new();
    let mut empty = Value::Null;
    let mut mine_any = false;
    if on {
        let mine = mine(s);
        let others = order.others(s);
        mine_any = !mine.is_empty();
        rows.extend(mine.iter().map(|d| device_row(d, "mine", warn_at)));
        rows.extend(others.iter().map(|d| device_row(d, "others", warn_at)));
        if others.is_empty() {
            empty = if s.discovering {
                "Looking for devices…"
            } else {
                "No devices found"
            }
            .into();
        }
    }
    let state = json!({
        "state": s.state,
        "on": on,
        "glyph": if on && connected { GLYPH_CONNECTED } else if on { GLYPH_ON } else { GLYPH_OFF },
        "sub": sub,
        "switch": on || s.state == "loading" || s.state == "turning-on",
        "switchable": !["loading", "turning-on", "turning-off"].contains(&s.state.as_str()) && unavailable.is_none(),
        "unavailable": unavailable,
        "discovering": s.discovering,
        "mine": mine_any,
        "others_empty": empty,
    });
    (state, rows)
}

fn device_row(d: &Dev, group: &str, warn_at: i64) -> Value {
    let (kind, glyph) = icon_info(d.icon.as_deref());
    let mut row = json!({
        "id": d.path, "group": group, "name": d.name, "glyph": glyph,
        "sub": if d.connected { Value::from("Connected") } else { Value::Null },
        "connected": d.connected, "paired": d.paired, "info": d.paired,
        "kind": kind, "address": d.address,
    });
    let level = d.battery;
    if let (Some(row), Some(shown)) = (
        row.as_object_mut(),
        charge::shown(level, false, None, warn_at).as_object(),
    ) {
        row.extend(shown.clone());
    }
    row
}

#[must_use]
pub(super) fn any_battery(objs: Option<&Objects>) -> bool {
    objs.is_some_and(|objs| objs.values().any(|ifaces| ifaces.contains_key(BATTERY)))
}

#[must_use]
pub(super) fn connected_devices(objs: &Objects) -> BTreeSet<String> {
    objs.iter()
        .filter(|(_, ifaces)| {
            ifaces
                .get(DEVICE)
                .is_some_and(|d| py::truthy_opt(d.get("Connected")))
        })
        .map(|(path, _)| path.clone())
        .collect()
}

pub(super) fn bar(objs: Option<&Objects>) -> Value {
    let Some(objs) = objs else {
        return bar_of("off", &[]);
    };
    let powered = objs
        .values()
        .filter_map(|i| i.get(ADAPTER))
        .any(|a| py::truthy_opt(a.get("Powered")));
    if !powered {
        return bar_of("off", &[]);
    }
    let devices: Vec<String> = objs
        .values()
        .filter_map(|i| i.get(DEVICE))
        .filter(|d| py::truthy_opt(d.get("Connected")))
        .map(|d| alias_or_name(d).unwrap_or_else(|| "a device".into()))
        .collect();
    bar_of(
        if devices.is_empty() {
            "on"
        } else {
            "connected"
        },
        &devices,
    )
}

fn bar_of(kind: &str, devices: &[String]) -> Value {
    let glyph = match kind {
        "off" => GLYPH_OFF,
        "on" => BAR_ON,
        _ => GLYPH_CONNECTED,
    };
    let tip = match kind {
        "off" => "Bluetooth is off".to_string(),
        "on" => "Bluetooth".to_string(),
        _ => devices.join("\n"),
    };
    json!({"kind": kind, "devices": devices, "glyph": glyph, "tooltip": tip})
}
