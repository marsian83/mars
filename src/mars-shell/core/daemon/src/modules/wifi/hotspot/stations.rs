use std::path::PathBuf;
use std::process::Command;

use serde_json::{Map, Value, json};
use tokio::fs;

use super::user;
use crate::modules::wifi::{HOTSPOT_INTERFACE, hotspot_state_path};
use crate::util::{py, system_root};

#[derive(Clone, Debug, Default)]
pub(crate) struct Station {
    pub(super) mac: String,
    pub(super) ip: String,
    pub(super) name: String,
    pub(super) seconds: i64,
    pub(super) down: i64,
    pub(super) up: i64,
    pub(super) dbm: Option<i64>,
}

fn leases_path() -> PathBuf {
    hotspot_state_path().with_file_name("leases")
}

fn bound_path() -> PathBuf {
    system_root()
        .join("var/lib/mars-hotspot")
        .join(format!("{}.json", user()))
}

fn leases(text: &str) -> Map<String, Value> {
    let mut found = Map::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if let [_, mac, ip, name, ..] = parts[..] {
            let name = if name == "*" { "" } else { name };
            found.insert(mac.to_lowercase(), json!([ip, name]));
        }
    }
    found
}

fn first_number(value: &str) -> Option<i64> {
    value.split_whitespace().next().and_then(py::int)
}

pub(crate) fn stations() -> Vec<Station> {
    let Ok(out) = Command::new("iw")
        .args(["dev", HOTSPOT_INTERFACE, "station", "dump"])
        .output()
    else {
        return Vec::new();
    };
    let known = leases(&std::fs::read_to_string(leases_path()).unwrap_or_default());
    let mut found: Vec<Station> = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(rest) = line.strip_prefix("Station ") {
            let mac = rest.split_whitespace().next().unwrap_or("").to_lowercase();
            let lease = known.get(&mac);
            let text = |at: usize| lease.and_then(|l| l[at].as_str()).unwrap_or("").to_string();
            found.push(Station {
                ip: text(0),
                name: text(1),
                mac,
                ..Station::default()
            });
            continue;
        }
        let (Some(station), Some((key, value))) = (found.last_mut(), line.trim().split_once(':'))
        else {
            continue;
        };
        let value = value.trim();
        match key {
            "connected time" => station.seconds = first_number(value).unwrap_or(station.seconds),
            "tx bytes" => station.down = py::int(value).unwrap_or(station.down),
            "rx bytes" => station.up = py::int(value).unwrap_or(station.up),
            "signal" => station.dbm = first_number(value).or(station.dbm),
            _ => {}
        }
    }
    found.sort_by_key(|s| s.seconds);
    found
}

pub(crate) async fn bound() -> Map<String, Value> {
    let read = fs::read(bound_path()).await.ok();
    match read.and_then(|b| serde_json::from_slice(&b).ok()) {
        Some(Value::Object(bound)) => bound,
        _ => Map::new(),
    }
}
