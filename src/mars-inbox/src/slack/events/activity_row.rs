use serde_json::{Value, json};

use crate::slack::Sl;
use crate::slack::sync::{ACTIVITY, Incoming};
use crate::store::{Message, status};

pub(super) async fn add_activity(sl: &Sl, chat: &str, kept: &Incoming, what: &str, emoji: &str) {
    let Ok(mut raw) = serde_json::from_slice::<Value>(&kept.raw) else {
        return;
    };
    raw["_origin"] = json!(chat);
    raw["_activity"] = json!(what);
    raw["_message"] = json!(kept.id);
    if !emoji.is_empty() {
        raw["_emoji"] = json!(emoji);
    }
    let id = if what == "reaction" {
        format!("{}~{}~{emoji}", kept.id, kept.sender)
    } else {
        kept.id.clone()
    };
    let raw = serde_json::to_vec(&raw).unwrap_or_default();
    let line = Message {
        chat: ACTIVITY,
        id: &id,
        sender: &kept.sender,
        sender_name: &kept.sender_name,
        from_me: false,
        ts: kept.ts,
        kind: kept.kind,
        text: &kept.text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    if sl.store.add_message(line, true, true).unwrap_or(false) {
        sl.announce(ACTIVITY, &id).await;
        sl.chat_changed(ACTIVITY).await;
    }
}
