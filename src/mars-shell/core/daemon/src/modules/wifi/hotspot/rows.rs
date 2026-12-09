use serde_json::{Map, Value, json};

use super::Power;
use super::passes::{PASS_LASTS_SECONDS, live_passes, made_at, pass_id};
use super::settings_store::strings;
use super::state::{running, state_word};
use super::stations::Station;
use crate::modules::wifi::view::{band, duration};
use crate::util::{now_s, py};

fn generation(mode: Option<&str>) -> &'static str {
    match mode {
        Some("ax") => "Wi-Fi 6",
        Some("ac") => "Wi-Fi 5",
        Some("n") => "Wi-Fi 4",
        _ => "",
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "whole seconds, truncated toward zero as Python's int() does"
)]
fn python_int(x: f64) -> i64 {
    x.trunc() as i64
}

fn expires_in(seconds: f64) -> String {
    if seconds >= 3600.0 {
        format!("Expires in {} h", py::round(seconds / 3600.0))
    } else {
        format!(
            "Expires in {} min",
            python_int((seconds / 60.0).floor()).max(1)
        )
    }
}

fn joined_words(parts: &[&str], between: &str) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(between)
}

pub(crate) struct Shown<'a> {
    pub state: &'a Map<String, Value>,
    pub asked: Option<Power>,
    pub settings: Option<&'a Map<String, Value>>,
    pub stations: &'a [Station],
    pub bound: &'a Map<String, Value>,
    pub summary: String,
    pub failed: Option<String>,
}

fn subtitle(state: &Map<String, Value>, running: bool, asked: Option<Power>) -> String {
    if !running {
        return "Off".into();
    }
    match state_word(state) {
        "on" => {
            let freq = state.get("freq").and_then(Value::as_i64).unwrap_or(0);
            let channel = state
                .get("channel")
                .map_or_else(|| "?".into(), py::stringify);
            let channel = format!("Channel {channel}");
            let mode = state.get("mode").and_then(Value::as_str);
            joined_words(&[band(freq), generation(mode), &channel], " · ")
        }
        "waiting" => "Waiting for Wi-Fi".into(),
        "error" => "Not running".into(),
        _ if asked == Some(Power::Stop) => "Stopping…".into(),
        _ => "Starting…".into(),
    }
}

fn station_row(station: &Station, guests: &[&str]) -> Value {
    let mac = station.mac.to_uppercase();
    let guest = guests.contains(&station.mac.as_str());
    let connected = format!("Connected {}", duration(station.seconds));
    let dbm = station.dbm.map(|d| format!("{d} dBm")).unwrap_or_default();
    let tip = [
        station.ip.as_str(),
        &mac,
        if guest { "Guest pass" } else { "" },
        &connected,
        &dbm,
    ];
    json!({"mac": station.mac, "name": station.name, "ip": station.ip, "down": station.down,
           "up": station.up,
           "tooltip": joined_words(&tip, " · "), "pass": guest})
}

fn pass_row(pass: &Value, used: Option<&Value>, here: &[&str], now: f64) -> Value {
    let id = pass_id(pass);
    let password = pass.get("password").cloned().unwrap_or(Value::Null);
    let Some(used) = used else {
        let left = made_at(pass) + PASS_LASTS_SECONDS - now;
        return json!({"id": id, "password": password, "used": false, "sub": expires_in(left)});
    };
    let mac = used.get("mac").and_then(Value::as_str).unwrap_or("");
    let device = used
        .get("name")
        .filter(|n| py::truthy(n))
        .map_or_else(|| mac.to_uppercase(), py::stringify);
    if here.contains(&mac) {
        return json!({"id": id, "password": password, "used": true, "device": device, "sub": "Connected"});
    }
    let at = used.get("at").and_then(Value::as_f64).unwrap_or(now);
    json!({"id": id, "password": password, "used": true, "device": device, "sub": "", "joined_at": python_int(at * 1000.0)})
}

fn mac_of(row: &Value) -> Option<&str> {
    row.get("mac").and_then(Value::as_str)
}

fn still_waiting<'a>(
    state: &'a Map<String, Value>,
    settings: &Map<String, Value>,
) -> Vec<&'a Value> {
    let decided: Vec<String> =
        [strings(settings, "allowed"), strings(settings, "blocked")].concat();
    state
        .get("pending")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|w| !decided.iter().any(|d| Some(d.as_str()) == mac_of(w)))
        .collect()
}

fn client_rows(shown: &Shown, waiting: &[&Value]) -> Vec<Value> {
    let guests: Vec<&str> = shown.bound.values().filter_map(mac_of).collect();
    shown
        .stations
        .iter()
        .filter(|s| !waiting.iter().any(|w| mac_of(w) == Some(s.mac.as_str())))
        .map(|s| station_row(s, &guests))
        .collect()
}

fn pass_rows(shown: &Shown, settings: &Map<String, Value>, on: bool) -> Vec<Value> {
    let here: Vec<&str> = if on {
        shown.stations.iter().map(|s| s.mac.as_str()).collect()
    } else {
        Vec::new()
    };
    let now = now_s();
    live_passes(settings, shown.bound, now)
        .iter()
        .map(|pass| pass_row(pass, shown.bound.get(pass_id(pass)), &here, now))
        .collect()
}

#[must_use]
pub(crate) fn topic(shown: &Shown) -> Value {
    let state = shown.state;
    let running = running(state, shown.asked);
    let on = running && state_word(state) == "on";
    let empty = Map::new();
    let settings = shown.settings.unwrap_or(&empty);
    let pending = if on {
        still_waiting(state, settings)
    } else {
        Vec::new()
    };
    let clients = if on {
        client_rows(shown, &pending)
    } else {
        Vec::new()
    };
    let error = if running && state_word(state) == "error" {
        Some(
            state
                .get("detail")
                .filter(|d| py::truthy(d))
                .map_or_else(|| "Something went wrong".to_string(), py::stringify),
        )
    } else {
        shown.failed.clone()
    };
    let mut out = json!({
        "state": state_word(state), "running": running,
        "subtitle": subtitle(state, running, shown.asked), "summary": shown.summary,
        "error": error, "pending": pending, "clients": clients, "blocked": strings(settings, "blocked"),
    });
    if let Some(settings) = shown.settings {
        out["name"] = settings.get("name").cloned().unwrap_or(Value::Null);
        out["password"] = settings.get("password").cloned().unwrap_or(Value::Null);
        out["vpn"] = settings.get("vpn").is_none_or(py::truthy).into();
        out["approve"] = settings.get("approve").is_some_and(py::truthy).into();
        out["passes"] = pass_rows(shown, settings, on).into();
    }
    out
}
