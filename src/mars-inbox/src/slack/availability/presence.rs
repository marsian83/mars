use crate::lock::lock;
use std::sync::Arc;

use serde_json::Value;

use super::changes::changed;
use crate::slack::{Sl, activity};

fn presence_users(event: &Value) -> Vec<String> {
    match event.get("users").and_then(Value::as_array) {
        Some(users) => users
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        None => event
            .get("user")
            .and_then(Value::as_str)
            .map(str::to_string)
            .into_iter()
            .collect(),
    }
}

pub(in crate::slack) async fn on_presence(sl: &Arc<Sl>, event: &Value) {
    let presence = event
        .get("presence")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !matches!(presence, "active" | "away") {
        return;
    }
    for id in presence_users(event) {
        {
            let mut watched = lock(&sl.availability);
            if !watched.subscribed.contains(&id) {
                continue;
            }
            watched.presence.insert(id.clone(), presence.to_string());
        }
        changed(sl, &id).await;
    }
}

pub(in crate::slack) async fn on_manual_presence(sl: &Arc<Sl>, event: &Value) {
    let away = event.get("presence").and_then(Value::as_str) == Some("away");
    set_away_by_hand(sl, away);
    changed(sl, &sl.me_id()).await;
    if !away {
        activity::tickle(sl);
    }
}

pub(in crate::slack) fn set_away_by_hand(sl: &Sl, away: bool) {
    let me = sl.me_id();
    let mut watched = lock(&sl.availability);
    watched.away_by_hand = Some(away);
    watched
        .presence
        .insert(me, if away { "away" } else { "active" }.to_string());
}

pub(in crate::slack) fn set_own_presence(sl: &Sl, presence: &str) {
    if matches!(presence, "active" | "away") {
        let me = sl.me_id();
        lock(&sl.availability)
            .presence
            .insert(me, presence.to_string());
    }
}
