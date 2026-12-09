use std::io;
use std::path::Path;

use serde_json::{Map, Value, json};
use tokio::fs;
use tokio::io::AsyncWriteExt;

use crate::modules::wifi::hotspot_settings_path;
use crate::util::{py, random_hex};

const PASSWORD_LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
const PASSWORD_GROUPS: usize = 3;
const PASSWORD_GROUP_LETTERS: usize = 4;
const NAME_MAX_BYTES: usize = 32;
const PASSWORD_LENGTHS: std::ops::RangeInclusive<usize> = 8..=63;

fn is_settings(settings: &Map<String, Value>) -> bool {
    settings.get("name").is_some_and(Value::is_string)
        && settings.get("password").is_some_and(Value::is_string)
}

pub(crate) async fn settings() -> Option<Map<String, Value>> {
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

pub(super) async fn settings_or_first_ones() -> io::Result<Map<String, Value>> {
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

pub(super) async fn edit<F>(change: F) -> io::Result<()>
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
pub(crate) fn new_password() -> String {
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

pub(super) fn check(name: &str, password: &str) -> Option<&'static str> {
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

pub(super) fn strings(settings: &Map<String, Value>, key: &str) -> Vec<String> {
    settings
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect()
}
