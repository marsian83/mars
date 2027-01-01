use std::collections::{BTreeMap, BTreeSet};

use mars_power_state::battery::DeviceCharge;
use serde_json::{Map, Value, json};

use super::bearers;
use super::products::{self, Recognised};
use crate::modules::media::unicode::casefold;
use crate::util::charge;
use crate::util::le_name::without_le_ending;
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
const PUBLIC_ADDRESS: &str = "public";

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
    let Some((_, adapter)) = adapter_in_use(objs) else {
        return json!({"available": false, "powered": false, "devices": []});
    };
    let devices: Vec<Value> = objs
        .iter()
        .filter_map(|(path, i)| i.get(DEVICE).map(|d| (path, d, bearers::connected(i))))
        .filter(|(_, d, _)| py::truthy_opt(d.get("Paired")))
        .map(|(path, d, connected)| {
            let name = alias_or_name(d).unwrap_or_else(|| "Device".into());
            json!({"id": path, "name": name, "kind": icon_info(s_of(d.get("Icon")).as_deref()).0, "connected": connected})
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
    let sent = device.get("Name").filter(|name| py::truthy_opt(Some(name)));
    let alias = device
        .get("Alias")
        .filter(|alias| py::truthy_opt(Some(alias)));
    match alias {
        Some(given) if Some(given) != sent => s_of(Some(given)),
        _ => s_of(sent).map(|name| without_le_ending(&name).to_string()),
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Dev {
    pub path: String,
    pub name: String,
    pub naming: Naming,
    pub address: String,
    pub address_kind: AddressKind,
    pub icon: Option<String>,
    pub announced: Option<products::Category>,
    pub model_number: Option<products::ModelNumber>,
    pub paired: bool,
    pub connected: bool,
    pub rssi: Option<f64>,
    pub battery: Option<DeviceCharge>,
    pub heard: Vec<products::Advert>,
    pub advert: Option<products::Advert>,
    pub product: Option<Recognised>,
    pub services: Vec<String>,
    pub service: Option<products::ServiceIndex>,
    pub twin_of: Option<String>,
    pub pairs_through: Option<String>,
    pub hidden: bool,
    pub shown: Option<Shown>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Naming {
    Sent,
    Alias,
    Unnamed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AddressKind {
    Public,
    Random,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub id: Option<String>,
    pub brand: String,
    pub full_name: String,
    pub kind: Option<&'static str>,
    pub icon: Option<&'static str>,
    pub picture: String,
    pub intro: Option<String>,
    pub extension: Option<String>,
}

impl Dev {
    #[must_use]
    pub(crate) fn listed_when_found(&self) -> bool {
        let known_product = self.product.is_some() && (self.named() || self.in_pairing_mode());
        (self.naming == Naming::Sent || known_product) && !self.hidden
    }

    #[must_use]
    pub(crate) fn wired(&self) -> bool {
        !self.connected && self.battery.is_some_and(|battery| battery.by_cable)
    }

    #[must_use]
    pub(crate) fn in_pairing_mode(&self) -> bool {
        self.advert.is_some_and(|advert| advert.pairing_mode)
    }

    #[must_use]
    pub(crate) fn seeks_twin(&self) -> bool {
        self.in_pairing_mode() && self.address_kind == AddressKind::Random
    }

    #[must_use]
    pub(crate) fn is(&self, product: products::ProductIndex) -> bool {
        self.product.is_some_and(|known| known.product == product)
    }

    #[must_use]
    pub(crate) fn named(&self) -> bool {
        self.naming != Naming::Unnamed
    }

    #[must_use]
    pub(crate) fn signal(&self) -> f64 {
        self.rssi.unwrap_or(NO_SIGNAL_RSSI)
    }
}

pub(crate) struct Read {
    pub state: String,
    pub adapter: Option<String>,
    pub discovering: bool,
    pub devices: Vec<Dev>,
}

fn adapter_in_use(objs: &Objects) -> Option<(&String, &Map<String, Value>)> {
    let adapters = || {
        objs.iter()
            .filter_map(|(path, ifaces)| ifaces.get(ADAPTER).map(|adapter| (path, adapter)))
    };
    adapters()
        .find(|(_, adapter)| py::truthy_opt(adapter.get("Powered")))
        .or_else(|| adapters().next())
}

pub(super) fn read(objs: Option<&Objects>) -> Read {
    let mut s = Read {
        state: "nobluez".into(),
        adapter: None,
        discovering: false,
        devices: vec![],
    };
    let Some(objs) = objs else { return s };
    let Some((apath, a)) = adapter_in_use(objs) else {
        s.state = "noadapter".into();
        return s;
    };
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
            s.devices.push(device_of(path, d, ifaces));
        }
    }
    s
}

fn device_of(
    path: &str,
    d: &Map<String, Value>,
    ifaces: &BTreeMap<String, Map<String, Value>>,
) -> Dev {
    let address = s_of(d.get("Address")).unwrap_or_default();
    let own_alias = d
        .get("Alias")
        .filter(|alias| py::truthy_opt(Some(alias)))
        .and_then(Value::as_str)
        .is_some_and(|alias| alias != address.replace(':', "-"));
    let naming = if d.get("Name").is_some_and(|v| !v.is_null()) {
        Naming::Sent
    } else if own_alias {
        Naming::Alias
    } else {
        Naming::Unnamed
    };
    let address_kind = if s_of(d.get("AddressType")).is_none_or(|kind| kind == PUBLIC_ADDRESS) {
        AddressKind::Public
    } else {
        AddressKind::Random
    };
    let heard = products::adverts_of(d, address_kind);
    let advert = heard.first().copied();
    let services = service_uuids(d);
    Dev {
        path: path.to_string(),
        name: alias_or_name(d)
            .unwrap_or_else(|| s_of(d.get("Address")).unwrap_or_else(|| "?".into())),
        naming,
        address,
        address_kind,
        icon: s_of(d.get("Icon")),
        announced: products::announced(d, &services),
        model_number: d
            .get("Modalias")
            .and_then(Value::as_str)
            .and_then(products::ModelNumber::of_modalias),
        paired: py::truthy_opt(d.get("Paired")) || py::truthy_opt(d.get("Bonded")),
        connected: bearers::connected(ifaces),
        rssi: d.get("RSSI").and_then(Value::as_f64),
        battery: ifaces
            .get(BATTERY)
            .and_then(|b| b.get("Percentage"))
            .and_then(Value::as_i64)
            .map(|percent| DeviceCharge {
                percent,
                charging: false,
                by_cable: false,
            }),
        heard,
        advert,
        product: None,
        services,
        service: None,
        twin_of: None,
        pairs_through: None,
        hidden: py::truthy_opt(d.get("Blocked")),
        shown: None,
    }
}

fn service_uuids(d: &Map<String, Value>) -> Vec<String> {
    d.get("UUIDs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_ascii_lowercase)
        .collect()
}

#[derive(Default)]
pub(super) struct Order(Vec<String>);

impl Order {
    fn others<'d>(&mut self, s: &'d Read) -> Vec<&'d Dev> {
        let found: BTreeMap<&str, &Dev> = s
            .devices
            .iter()
            .filter(|d| !d.paired && d.listed_when_found())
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
            nearest_first.sort_by(|a, b| b.signal().total_cmp(&a.signal()));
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
    mine.sort_by_key(|d| (!(d.connected || d.wired()), casefold(&d.name)));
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
    let icon = d
        .shown
        .as_ref()
        .and_then(|shown| shown.icon)
        .or(d.icon.as_deref());
    let (bluez_kind, glyph) = icon_info(icon);
    let kind = d
        .shown
        .as_ref()
        .and_then(|shown| shown.kind)
        .unwrap_or(bluez_kind);
    let sub = if d.connected {
        Value::from("Connected")
    } else if d.wired() {
        Value::from("Connected by cable")
    } else {
        maker_line(d).map_or(Value::Null, Value::from)
    };
    let mut row = json!({
        "id": d.path, "group": group, "name": d.name, "glyph": glyph,
        "sub": sub,
        "connected": d.connected, "wired": d.wired(), "paired": d.paired, "info": d.paired,
        "kind": kind, "address": d.address,
    });
    if let (Some(row), Some(shown)) = (row.as_object_mut(), d.shown.as_ref()) {
        row.insert("product".into(), product_fields(shown, kind));
    }
    let level = d.battery.map(|battery| battery.percent);
    let charging = d.battery.is_some_and(|battery| battery.charging);
    if let (Some(row), Some(shown)) = (
        row.as_object_mut(),
        charge::shown(level, charging, None, warn_at).as_object(),
    ) {
        row.extend(shown.clone());
    }
    row
}

#[must_use]
pub(super) fn connected_devices(objs: &Objects) -> BTreeSet<String> {
    objs.iter()
        .filter(|(_, ifaces)| bearers::connected(ifaces))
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
        .filter(|i| bearers::connected(i))
        .filter_map(|i| i.get(DEVICE))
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

fn maker_line(d: &Dev) -> Option<String> {
    let shown = d.shown.as_ref()?;
    if d.paired || products::names_brand(&d.name, &shown.brand) {
        return None;
    }
    Some(shown.brand.clone())
}

fn product_fields(shown: &Shown, kind: &str) -> Value {
    json!({
        "id": shown.id, "brand": shown.brand, "name": shown.full_name,
        "kind": kind, "picture": shown.picture, "intro": shown.intro,
        "extension": shown.extension,
    })
}
