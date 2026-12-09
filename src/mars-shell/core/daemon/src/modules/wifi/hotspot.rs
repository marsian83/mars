use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::fs;
use tokio::io::AsyncWriteExt;
use tokio::time::Instant;

use super::view::{band, duration};
use super::{HOTSPOT_INTERFACE, Watcher, hotspot_settings_path, hotspot_state_path};
use crate::args;
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::util::inotify::{self, Event, Happened, Inotify};
use crate::util::{now_s, py, qr, random_hex, system_root};

pub(super) const START_WAIT: Duration = Duration::from_secs(8);
const PASS_LASTS_SECONDS: f64 = 24.0 * 3600.0;
const PASSWORD_LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
const PASSWORD_GROUPS: usize = 3;
const PASSWORD_GROUP_LETTERS: usize = 4;
const PASS_ID_DIGITS: usize = 8;
const NAME_MAX_BYTES: usize = 32;
const PASSWORD_LENGTHS: std::ops::RangeInclusive<usize> = 8..=63;
const NOT_INSTALLED: &str = "The hotspot isn't installed yet: run setup (Super+Shift+R).";
const COULDNT_START: &str = "Couldn't start";
const FAILED: &str = "failed";

#[derive(Clone, Debug, Default)]
pub(super) struct Station {
    mac: String,
    ip: String,
    name: String,
    seconds: i64,
    down: i64,
    up: i64,
    dbm: Option<i64>,
}

fn leases_path() -> PathBuf {
    hotspot_state_path().with_file_name("leases")
}

fn user() -> String {
    ["LOGNAME", "USER", "LNAME", "USERNAME"]
        .iter()
        .find_map(|name| env::var(name).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}

fn unit() -> String {
    format!("mars-hotspot@{}.service", user())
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

pub(super) fn stations() -> Vec<Station> {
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

pub(super) async fn bound() -> Map<String, Value> {
    let read = fs::read(bound_path()).await.ok();
    match read.and_then(|b| serde_json::from_slice(&b).ok()) {
        Some(Value::Object(bound)) => bound,
        _ => Map::new(),
    }
}

fn is_settings(settings: &Map<String, Value>) -> bool {
    settings.get("name").is_some_and(Value::is_string)
        && settings.get("password").is_some_and(Value::is_string)
}

pub(super) async fn settings() -> Option<Map<String, Value>> {
    let bytes = fs::read(hotspot_settings_path()).await.ok()?;
    let Ok(Value::Object(mut found)) = serde_json::from_slice::<Value>(&bytes) else {
        return None;
    };
    if !is_settings(&found) {
        return None;
    }
    for (key, default) in [
        ("blocked", json!([])),
        ("vpn", json!(true)),
        ("approve", json!(true)),
        ("allowed", json!([])),
        ("passes", json!([])),
    ] {
        found.entry(key).or_insert(default);
    }
    Some(found)
}

async fn machine_name() -> String {
    let name = fs::read_to_string("/proc/sys/kernel/hostname")
        .await
        .unwrap_or_default();
    name.trim().to_string()
}

async fn settings_or_first_ones() -> io::Result<Map<String, Value>> {
    if let Some(found) = settings().await {
        return Ok(found);
    }
    let mut made = Map::new();
    made.insert("name".into(), machine_name().await.into());
    made.insert("password".into(), new_password().into());
    made.insert("blocked".into(), json!([]));
    made.insert("vpn".into(), true.into());
    made.insert("approve".into(), true.into());
    made.insert("allowed".into(), json!([]));
    made.insert("passes".into(), json!([]));
    save(&made).await?;
    Ok(made)
}

async fn save(settings: &Map<String, Value>) -> io::Result<()> {
    let path = hotspot_settings_path();
    let dir = path.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(dir).await?;
    let temporary = dir.join(format!(".hotspot.{}", random_hex()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)
        .await?;
    let text = py::dumps(settings, b" ");
    file.write_all(text.as_bytes()).await?;
    file.flush().await?;
    drop(file);
    fs::rename(&temporary, &path).await
}

async fn edit<F>(change: F) -> io::Result<()>
where
    F: FnOnce(&mut Map<String, Value>),
{
    let mut found = settings_or_first_ones().await?;
    change(&mut found);
    save(&found).await
}

fn random_number() -> u64 {
    u64::from_str_radix(&random_hex(), 16).expect("random_hex gives hex digits")
}

#[must_use]
pub(super) fn new_password() -> String {
    let mut bits = random_number();
    let base = PASSWORD_LETTERS.len() as u64;
    let mut groups = Vec::with_capacity(PASSWORD_GROUPS);
    for _ in 0..PASSWORD_GROUPS {
        let mut group = String::with_capacity(PASSWORD_GROUP_LETTERS);
        for _ in 0..PASSWORD_GROUP_LETTERS {
            let at = usize::try_from(bits % base).expect("below the alphabet's length");
            group.push(char::from(PASSWORD_LETTERS[at]));
            bits /= base;
        }
        groups.push(group);
    }
    groups.join("-")
}

fn check(name: &str, password: &str) -> Option<&'static str> {
    if name.is_empty() || name.len() > NAME_MAX_BYTES || name.chars().any(|c| u32::from(c) < 32) {
        return Some("Name: up to 32 characters");
    }
    if !PASSWORD_LENGTHS.contains(&password.chars().count()) {
        return Some("Password: 8 to 63 characters");
    }
    if !password.chars().all(|c| (' '..='~').contains(&c)) {
        return Some("Password: no accents or emoji");
    }
    if password != py::strip(password) {
        return Some("Password: no space at either end");
    }
    None
}

fn strings(settings: &Map<String, Value>, key: &str) -> Vec<String> {
    settings
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect()
}

fn made_at(pass: &Value) -> f64 {
    pass.get("made").and_then(Value::as_f64).unwrap_or(0.0)
}

fn pass_id(pass: &Value) -> &str {
    pass.get("id").and_then(Value::as_str).unwrap_or("")
}

fn live_passes(settings: &Map<String, Value>, used: &Map<String, Value>, now: f64) -> Vec<Value> {
    settings
        .get("passes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|pass| used.contains_key(pass_id(pass)) || now - made_at(pass) < PASS_LASTS_SECONDS)
        .cloned()
        .collect()
}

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Power {
    Start,
    Stop,
}

impl Power {
    fn verb(self) -> &'static str {
        match self {
            Power::Start => "start",
            Power::Stop => "stop",
        }
    }
}

pub(super) struct Asked {
    power: Power,
    at: Instant,
    reply: Reply,
}

impl Asked {
    pub(super) fn deadline(&self) -> Instant {
        self.at + START_WAIT
    }
}

pub(super) struct StateFolder {
    folder: PathBuf,
    watch: Option<i32>,
}

impl StateFolder {
    pub(super) fn follow(inotify: &Inotify) -> Self {
        let state_path = hotspot_state_path();
        let folder = state_path.parent().map(PathBuf::from).unwrap_or_default();
        let watch = inotify
            .add(&folder, inotify::dir_changes())
            .inspect_err(|e| {
                log::warn!(
                    "wifi: the hotspot's state isn't followed yet: {}: {e}",
                    folder.display()
                );
            })
            .ok();
        Self { folder, watch }
    }

    pub(super) fn is_followed(&self) -> bool {
        self.watch.is_some()
    }

    pub(super) fn follow_again(&mut self, inotify: &Inotify) -> bool {
        self.watch = inotify.add(&self.folder, inotify::dir_changes()).ok();
        if self.watch.is_some() {
            log::info!("wifi: the hotspot's state is followed again");
        }
        self.watch.is_some()
    }

    pub(super) fn heard(&mut self, events: &[Event]) {
        let ended = events
            .iter()
            .any(|event| Some(event.wd) == self.watch && event.flags.contains(Happened::IGNORED));
        if ended {
            log::warn!(
                "wifi: {} went away: the hotspot's state is looked for again",
                self.folder.display()
            );
            self.watch = None;
        }
    }
}

#[derive(Deserialize)]
struct StateFile {
    state: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    user: Option<String>,
    #[serde(default)]
    since: Option<f64>,
}

#[derive(Debug, PartialEq)]
struct GaveUp {
    reason: String,
    since: f64,
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct HotspotState {
    pub(super) shown: Map<String, Value>,
    gave_up: Option<GaveUp>,
    held_by: Option<String>,
}

impl HotspotState {
    #[must_use]
    pub(super) fn off() -> Self {
        let mut shown = Map::new();
        shown.insert("state".into(), "off".into());
        Self {
            shown,
            ..Self::default()
        }
    }

    #[must_use]
    pub(super) fn read(text: &str) -> Self {
        Self::read_for(text, &user())
    }

    fn read_for(text: &str, own_user: &str) -> Self {
        let (Ok(written), Ok(file)) = (
            serde_json::from_str::<Map<String, Value>>(text),
            serde_json::from_str::<StateFile>(text),
        ) else {
            return Self::off();
        };
        let writer = file.user.filter(|writer| writer != own_user);
        match (file.state.as_str(), writer) {
            (FAILED, None) => Self {
                gave_up: file.since.map(|since| GaveUp {
                    reason: file.detail,
                    since,
                }),
                ..Self::off()
            },
            (FAILED, Some(_)) => Self::off(),
            (_, Some(other)) => Self {
                held_by: Some(other),
                ..Self::off()
            },
            (_, None) => Self {
                shown: written,
                ..Self::default()
            },
        }
    }

    #[must_use]
    pub(super) fn failed_since(&self, unix_seconds: f64) -> Option<String> {
        self.gave_up
            .as_ref()
            .filter(|gave_up| !gave_up.reason.is_empty() && gave_up.since >= unix_seconds)
            .map(|gave_up| gave_up.reason.clone())
    }

    #[must_use]
    pub(super) fn in_use_by(&self) -> Option<String> {
        self.held_by
            .as_ref()
            .map(|other| format!("In use by {other}'s hotspot"))
    }
}

fn state_word(state: &Map<String, Value>) -> &str {
    state.get("state").and_then(Value::as_str).unwrap_or("off")
}

#[must_use]
pub(super) fn running(state: &Map<String, Value>, asked: Option<Power>) -> bool {
    match asked {
        Some(power) => power == Power::Start,
        None => state_word(state) != "off",
    }
}

pub(super) struct Shown<'a> {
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
pub(super) fn topic(shown: &Shown) -> Value {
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

fn failed(error: &io::Error) -> CmdError {
    CmdError::new("failed", error.to_string())
}

async fn systemctl(power: Power) -> Result<(), String> {
    let verb = power.verb();
    let out = tokio::process::Command::new("systemctl")
        .args([verb, "--no-block", "--no-ask-password", &unit()])
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    if err.contains("not found") || err.contains("not loaded") {
        return Err(NOT_INSTALLED.into());
    }
    Err(err
        .trim()
        .lines()
        .last()
        .map_or_else(|| format!("systemctl {verb} failed"), String::from))
}

impl Watcher {
    pub(super) async fn hotspot_act(&mut self, cmd: Cmd) {
        let answer = match cmd.verb.as_str() {
            "hotspot.power" => return self.hotspot_power(cmd).await,
            "hotspot.set" => change_settings(&cmd.args).await,
            "hotspot.allow" => match args::text(&cmd.args, "mac") {
                Ok(mac) => edited(allow_device(mac).await),
                Err(e) => Err(e),
            },
            "hotspot.block" => match args::text(&cmd.args, "mac") {
                Ok(mac) => edited(block_device(mac).await),
                Err(e) => Err(e),
            },
            "hotspot.unblock" => match args::text(&cmd.args, "mac") {
                Ok(mac) => edited(edit(|s| keep_out(s, "blocked", mac)).await),
                Err(e) => Err(e),
            },
            "hotspot.pass_new" => new_pass().await,
            "hotspot.pass_remove" => match args::text(&cmd.args, "id") {
                Ok(id) => edited(edit(|s| remove_pass(s, id)).await),
                Err(e) => Err(e),
            },
            "hotspot.random_password" => Ok(json!({"password": new_password()})),
            "hotspot.qr" => match args::text(&cmd.args, "text") {
                Ok(text) => match qr::rows(text).await {
                    Some(rows) => Ok(json!({"rows": rows})),
                    None => Err(CmdError::new("failed", "Couldn't make the QR code".into())),
                },
                Err(e) => Err(e),
            },
            verb => Err(CmdError::unknown(format!("no command {verb}"))),
        };
        cmd.reply.send(answer);
        self.publish().await;
    }

    async fn hotspot_power(&mut self, cmd: Cmd) {
        let Some(on) = cmd.args.get("on").and_then(Value::as_bool) else {
            return cmd
                .reply
                .err(CmdError::bad_request("on: true or false".into()));
        };
        if on && let Err(e) = settings_or_first_ones().await {
            return cmd.reply.err(failed(&e));
        }
        let power = if on { Power::Start } else { Power::Stop };
        let asked_at_unix_seconds = now_s();
        if let Err(why) = systemctl(power).await {
            return cmd.reply.err(CmdError::new("failed", why));
        }
        if power == Power::Start {
            self.hotspot_failures_from = asked_at_unix_seconds;
        }
        if let Some(earlier) = self.hotspot_asked.take() {
            earlier.reply.ok(json!({}));
        }
        self.hotspot_asked = Some(Asked {
            power,
            at: Instant::now(),
            reply: cmd.reply,
        });
        self.settle_hotspot_ask(Instant::now());
        self.publish().await;
    }

    pub(super) fn settle_hotspot_ask(&mut self, now: Instant) {
        let Some(asked) = self.hotspot_asked.take() else {
            return;
        };
        let agrees = running(&self.hotspot.shown, None) == (asked.power == Power::Start);
        if agrees {
            return asked.reply.ok(json!({}));
        }
        let refused = self
            .hotspot
            .failed_since(self.hotspot_failures_from)
            .or_else(|| self.hotspot.in_use_by());
        if asked.power == Power::Start
            && let Some(why) = refused
        {
            return asked.reply.err(CmdError::new("failed", why));
        }
        if now < asked.deadline() {
            self.hotspot_asked = Some(asked);
            return;
        }
        match asked.power {
            Power::Start => asked
                .reply
                .err(CmdError::new("failed", COULDNT_START.into())),
            Power::Stop => asked.reply.ok(json!({})),
        }
    }

    pub(super) fn hotspot_asked_power(&self) -> Option<Power> {
        self.hotspot_asked.as_ref().map(|a| a.power)
    }
}

pub(super) async fn allow_device(mac: &str) -> io::Result<()> {
    edit(|s| allow(s, mac)).await
}

pub(super) async fn block_device(mac: &str) -> io::Result<()> {
    let used = bound().await;
    edit(|s| block(s, mac, &used)).await
}

fn edited(saved: io::Result<()>) -> Result<Value, CmdError> {
    saved.map(|()| json!({})).map_err(|e| failed(&e))
}

fn allow(settings: &mut Map<String, Value>, mac: &str) {
    let mut allowed = strings(settings, "allowed");
    allowed.push(mac.to_string());
    allowed.sort();
    allowed.dedup();
    settings.insert("allowed".into(), allowed.into());
    keep_out(settings, "blocked", mac);
}

fn block(settings: &mut Map<String, Value>, mac: &str, used: &Map<String, Value>) {
    let taken: Vec<&str> = used
        .iter()
        .filter(|(_, b)| b.get("mac").and_then(Value::as_str) == Some(mac))
        .map(|(id, _)| id.as_str())
        .collect();
    let mut blocked = strings(settings, "blocked");
    blocked.push(mac.to_string());
    blocked.sort();
    blocked.dedup();
    settings.insert("blocked".into(), blocked.into());
    keep_out(settings, "allowed", mac);
    let passes: Vec<Value> = settings
        .get("passes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|g| !taken.contains(&pass_id(g)))
        .cloned()
        .collect();
    settings.insert("passes".into(), passes.into());
}

fn keep_out(settings: &mut Map<String, Value>, list: &str, mac: &str) {
    let kept: Vec<String> = strings(settings, list)
        .into_iter()
        .filter(|m| m != mac)
        .collect();
    settings.insert(list.into(), kept.into());
}

fn remove_pass(settings: &mut Map<String, Value>, id: &str) {
    let kept: Vec<Value> = settings
        .get("passes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|g| pass_id(g) != id)
        .cloned()
        .collect();
    settings.insert("passes".into(), kept.into());
}

async fn new_pass() -> Result<Value, CmdError> {
    let id: String = random_hex().chars().take(PASS_ID_DIGITS).collect();
    let made = json!({"id": id, "password": new_password(), "made": now_s()});
    let used = bound().await;
    let saved = edit(|s| {
        let mut passes = live_passes(s, &used, now_s());
        passes.push(made);
        s.insert("passes".into(), passes.into());
    })
    .await;
    saved.map(|()| json!({"id": id})).map_err(|e| failed(&e))
}

async fn change_settings(args: &Value) -> Result<Value, CmdError> {
    let current = settings_or_first_ones().await.map_err(|e| failed(&e))?;
    let text = |key: &str| {
        args.get(key)
            .and_then(Value::as_str)
            .or_else(|| current.get(key).and_then(Value::as_str))
            .unwrap_or("")
            .to_string()
    };
    let (name, password) = (text("name"), text("password"));
    if let Some(why) = check(&name, &password) {
        return Err(CmdError::new("failed", why.into()));
    }
    let mut changes: Vec<(&str, Value)> = Vec::new();
    for key in ["name", "password", "vpn", "approve"] {
        if let Some(value) = args.get(key) {
            changes.push((key, value.clone()));
        }
    }
    edited(
        edit(|s| {
            for (key, value) in changes {
                s.insert(key.into(), value);
            }
        })
        .await,
    )
}

#[cfg(test)]
mod tests;
