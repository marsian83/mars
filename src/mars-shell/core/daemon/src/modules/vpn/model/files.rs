use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::util::py;
use crate::util::xdg;

#[derive(Clone, Debug)]
pub(in crate::modules::vpn) struct Paths {
    pub net: PathBuf,
    pub index: PathBuf,
    pub ks_mark: PathBuf,
    pub lan_mark: PathBuf,
    pub helper: PathBuf,
    pub state_dir: PathBuf,
}

impl Paths {
    pub(in crate::modules::vpn) fn from_env() -> Paths {
        let root = cfg!(debug_assertions)
            .then(|| std::env::var_os("MARS_SYSROOT"))
            .flatten()
            .filter(|v| !v.is_empty())
            .map_or_else(|| PathBuf::from("/"), PathBuf::from);
        let state_home = xdg::user_state();
        Paths::under(&root, &state_home.join("mars"))
    }

    pub(in crate::modules::vpn) fn under(root: &Path, state_dir: &Path) -> Paths {
        Paths {
            net: root.join("sys/class/net"),
            index: root.join("var/lib/mars-vpn/profiles.json"),
            ks_mark: root.join("run/mars-vpn/killswitch"),
            lan_mark: root.join("run/mars-vpn/lan"),
            helper: root.join("usr/lib/mars/root/vpn-helper"),
            state_dir: state_dir.to_path_buf(),
        }
    }

    pub(in crate::modules::vpn) fn state(&self) -> PathBuf {
        self.state_dir.join("vpn.json")
    }

    pub(in crate::modules::vpn) fn places(&self) -> PathBuf {
        self.state_dir.join("vpn-places.json")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::modules::vpn) struct Iface {
    pub name: String,
    pub wireguard: bool,
    pub rx_packets: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::modules::vpn) struct Files {
    pub index: Vec<Value>,
    pub state: Map<String, Value>,
    pub places: Map<String, Value>,
    pub killswitch: Option<String>,
    pub lan_in_effect: bool,
    pub net: Vec<Iface>,
    pub helper: bool,
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub(in crate::modules::vpn) fn read(p: &Paths) -> Files {
    let index = match read_json(&p.index) {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    };
    let obj = |v: Option<Value>| match v {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let killswitch = std::fs::read(&p.ks_mark)
        .ok()
        .map(|b| py::strip(&String::from_utf8_lossy(&b)).to_string())
        .filter(|s| !s.is_empty());
    let mut net = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&p.net) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let dir = p.net.join(&name);
            let wireguard = std::fs::read(dir.join("uevent"))
                .is_ok_and(|b| String::from_utf8_lossy(&b).contains("DEVTYPE=wireguard"));
            let rx_packets = if wireguard { rx_packets(&dir) } else { 0 };
            net.push(Iface {
                name,
                wireguard,
                rx_packets,
            });
        }
    }
    Files {
        index,
        state: obj(read_json(&p.state())),
        places: obj(read_json(&p.places())),
        killswitch,
        lan_in_effect: p.lan_mark.exists(),
        net,
        helper: p.helper.exists(),
    }
}

fn rx_packets(dir: &Path) -> i64 {
    let stats = dir.join("statistics");
    let mut out = [0i64; 4];
    for (i, f) in ["rx_bytes", "tx_bytes", "rx_packets", "tx_packets"]
        .iter()
        .enumerate()
    {
        let Some(n) = std::fs::read(stats.join(f))
            .ok()
            .and_then(|b| py::int(&String::from_utf8_lossy(&b)))
        else {
            return 0;
        };
        out[i] = n;
    }
    out[2]
}

pub(super) fn s<'a>(m: &'a Map<String, Value>, k: &str) -> Option<&'a str> {
    m.get(k).and_then(Value::as_str)
}

pub(super) fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn str_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

impl Files {
    pub(super) fn state_object(&self, key: &str) -> Option<&Map<String, Value>> {
        self.state.get(key).and_then(Value::as_object)
    }
}
