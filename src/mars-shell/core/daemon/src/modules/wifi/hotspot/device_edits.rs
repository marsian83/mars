use std::io;

use serde_json::{Map, Value, json};

use super::failed;
use super::passes::pass_id;
use super::settings_store::{check, edit, settings_or_first_ones, strings};
use super::stations::bound;
use crate::mailbox::CmdError;

pub(crate) async fn allow_device(mac: &str) -> io::Result<()> {
    edit(|s| allow(s, mac)).await
}

pub(crate) async fn block_device(mac: &str) -> io::Result<()> {
    let used = bound().await;
    edit(|s| block(s, mac, &used)).await
}

pub(super) fn edited(saved: io::Result<()>) -> Result<Value, CmdError> {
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

pub(super) fn keep_out(settings: &mut Map<String, Value>, list: &str, mac: &str) {
    let kept: Vec<String> = strings(settings, list)
        .into_iter()
        .filter(|m| m != mac)
        .collect();
    settings.insert(list.into(), kept.into());
}

pub(super) async fn change_settings(args: &Value) -> Result<Value, CmdError> {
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
