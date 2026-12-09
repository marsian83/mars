use std::sync::Arc;

use log::warn;
use serde_json::Value;

use crate::slack::{Sl, sync};

use super::field;
use super::incoming::incoming;

pub(super) async fn on_star(sl: &Arc<Sl>, event: &Value, starred: bool) {
    let item = &event["item"];
    let (chat, ts) = (
        field(item, "channel"),
        item.pointer("/message/ts")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    );
    if !chat.is_empty()
        && !ts.is_empty()
        && sl.store.set_starred(chat, ts, starred).unwrap_or(false)
    {
        sl.announce(chat, ts).await;
    }
}

pub(super) async fn on_message_event(sl: &Arc<Sl>, event: &Value) {
    let chat = field(event, "channel");
    if chat.is_empty() {
        return;
    }
    match field(event, "subtype") {
        "message_changed" => changed(sl, chat, &event["message"]).await,
        "message_deleted" => deleted(sl, chat, field(event, "deleted_ts")).await,
        "message_replied" => {
            let parent = &event["message"];
            if let Ok(Some((incoming, _))) = sync::keep(sl, chat, parent, false) {
                sl.announce(chat, &incoming.id).await;
            }
        }
        _ => incoming(sl, chat, event).await,
    }
}

async fn changed(sl: &Arc<Sl>, chat: &str, message: &Value) {
    let ts = field(message, "ts");
    let was = sl.store.message(chat, ts).ok().flatten();
    if field(message, "subtype") == "tombstone" {
        if sl.store.revoke_message(chat, ts).unwrap_or(false) {
            sync::keep(sl, chat, message, false).ok();
            sl.announce(chat, ts).await;
            sl.chat_changed(chat).await;
        }
        return;
    }
    let Ok(Some((incoming, added))) = sync::keep(sl, chat, message, false) else {
        return;
    };
    if !added
        && message.get("edited").is_some()
        && was.as_ref().is_some_and(|was| was.text != incoming.text)
        && let Err(e) = sl.store.edit_message(chat, ts, &incoming.text)
    {
        warn!("an edit in {chat}: {e}");
    }
    sl.announce(chat, ts).await;
    if !incoming.parent.is_empty() {
        sl.announce(chat, &incoming.parent).await;
    }
    sl.chat_changed(chat).await;
}

async fn deleted(sl: &Arc<Sl>, chat: &str, ts: &str) {
    if ts.is_empty() {
        return;
    }
    let has_replies = sl.store.replies_of(chat, ts).is_some_and(|r| r.count > 0);
    let gone = if has_replies {
        sl.store.revoke_message(chat, ts)
    } else {
        sl.store.delete_message(chat, ts)
    };
    if gone.unwrap_or(false)
        && let Some(bus) = sl.bus.get()
    {
        if has_replies {
            sl.announce(chat, ts).await;
        } else {
            bus.deleted(chat, ts).await;
        }
        bus.chat_changed(chat).await;
    }
}
