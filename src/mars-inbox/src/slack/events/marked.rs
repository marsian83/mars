use std::sync::Arc;

use anyhow::Result;
use log::warn;
use serde_json::Value;

use crate::lock::lock;
use crate::slack::{Sl, sync};

use super::field;
use crate::store::ChatFacts;

pub(super) async fn on_marked(sl: &Arc<Sl>, event: &Value) {
    let (chat, ts) = (field(event, "channel"), field(event, "ts"));
    if chat.is_empty() {
        return;
    }
    lock(&sl.marks).entry(chat.to_string()).or_default().0 = ts.to_string();
    let newest = sl.store.newest(chat).map(|(id, _)| id).unwrap_or_default();
    let left = event.get("unread_count_display").and_then(Value::as_u64);
    let all_read = match left {
        Some(left) => left == 0,
        None => !sync::later(&newest, ts),
    };
    let done = if all_read {
        sl.notes.forget(chat).await;
        sl.store.set_read(chat)
    } else {
        keep_unread(sl, chat, event, left)
    };
    if let Err(e) = done {
        warn!("{chat} read elsewhere: {e}");
    }
    sl.chat_changed(chat).await;
}

fn keep_unread(sl: &Sl, chat: &str, event: &Value, left: Option<u64>) -> Result<()> {
    let mentions = event
        .get("num_mentions_display")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let kind = sl.store.kind(chat);
    let unread = u32::try_from(left.unwrap_or(1).max(1)).unwrap_or(u32::MAX);
    sl.store
        .set_read(chat)
        .and_then(|()| {
            sl.store
                .describe_chat(chat, kind != "dm", ChatFacts::unread(unread))
        })
        .and_then(|()| {
            if mentions > 0 {
                sl.store.set_mentioned(chat)
            } else {
                Ok(())
            }
        })
}
