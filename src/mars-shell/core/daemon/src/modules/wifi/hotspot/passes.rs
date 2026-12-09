use serde_json::{Map, Value, json};

use super::failed;
use super::settings_store::{edit, new_password};
use super::stations::bound;
use crate::mailbox::CmdError;
use crate::util::{now_s, random_hex};

pub(super) const PASS_LASTS_SECONDS: f64 = 24.0 * 3600.0;
const PASS_ID_DIGITS: usize = 8;

pub(super) fn made_at(pass: &Value) -> f64 {
    pass.get("made").and_then(Value::as_f64).unwrap_or(0.0)
}

pub(super) fn pass_id(pass: &Value) -> &str {
    pass.get("id").and_then(Value::as_str).unwrap_or("")
}

pub(super) fn live_passes(
    settings: &Map<String, Value>,
    used: &Map<String, Value>,
    now: f64,
) -> Vec<Value> {
    settings
        .get("passes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|pass| used.contains_key(pass_id(pass)) || now - made_at(pass) < PASS_LASTS_SECONDS)
        .cloned()
        .collect()
}

pub(super) fn remove_pass(settings: &mut Map<String, Value>, id: &str) {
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

pub(super) async fn new_pass() -> Result<Value, CmdError> {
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
