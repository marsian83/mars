use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::util::objmgr::Objects;

pub(crate) const IWD: &str = "net.connman.iwd";
pub(crate) const DEVICE: &str = "net.connman.iwd.Device";
pub(crate) const ADAPTER: &str = "net.connman.iwd.Adapter";
pub(crate) const STATION: &str = "net.connman.iwd.Station";
pub(crate) const NETWORK: &str = "net.connman.iwd.Network";
pub(crate) const KNOWN: &str = "net.connman.iwd.KnownNetwork";
pub(crate) const DIAG: &str = "net.connman.iwd.StationDiagnostic";
pub(crate) const OFFLINE: [&str; 4] = ["off", "loading", "noiwd", "nodevice"];
pub(super) const DEFAULT_IFNAME: &str = "wlan0";

pub(super) fn prop<'a>(
    objs: &'a Objects,
    path: &str,
    iface: &str,
    name: &str,
) -> Option<&'a Value> {
    objs.get(path)?
        .get(iface)?
        .get(name)
        .filter(|v| !v.is_null())
}

pub(super) fn s_of(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(String::from)
}

pub(super) fn b_of(v: Option<&Value>, d: bool) -> bool {
    v.and_then(Value::as_bool).unwrap_or(d)
}

pub(super) fn objects<'a>(
    objs: &'a Objects,
    iface: &str,
) -> Vec<(&'a String, &'a Map<String, Value>)> {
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

pub(crate) fn joined_states(state: &str) -> bool {
    state == "connected" || state == "roaming"
}
