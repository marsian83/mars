//! Pins (`pins.add`/`remove`/`list`; Slack's never run out) and Save for later, which is the
//! shell's Star (`saved.add`/`delete`, or the older `stars.*` where saved isn't open to the
//! workspace). What you saved is marked on the messages held at start (`saved.list`).

use std::sync::Arc;

use anyhow::Result;
use log::{debug, info};
use serde_json::Value;

use super::api::{Unavailable, is_code};
use super::{Sl, sync};

/// Pins are kept as running out then (s): never, in practice.
const PINNED_UNTIL: i64 = i64::MAX / 2;
const SAVED_ASKED: &str = "100";

/// Pins a message in its chat (`seconds` > 0; Slack's pins don't run out), or unpins it.
pub async fn pin(sl: &Arc<Sl>, chat: &str, message: &str, seconds: u32) -> Result<()> {
    let method = if seconds > 0 {
        "pins.add"
    } else {
        "pins.remove"
    };
    match sl
        .api()?
        .call(method, &[("channel", chat), ("timestamp", message)])
        .await
    {
        Ok(_) => {}
        Err(e) if is_code(&e, "already_pinned") || is_code(&e, "no_pin") => {}
        Err(e) => return Err(e),
    }
    let until = if seconds > 0 { PINNED_UNTIL } else { 0 };
    sl.store.set_pin(chat, message, until, super::now())?;
    Ok(())
}

/// What `pins.list` gives: (message, when it was pinned) of the messages, each kept.
pub fn pinned_of(sl: &Sl, chat: &str, answer: &Value) -> Vec<(String, i64)> {
    let mut pinned = Vec::new();
    for item in answer
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(message) = item.get("message") else {
            continue;
        };
        let Some(ts) = message.get("ts").and_then(Value::as_str) else {
            continue;
        };
        if let Err(e) = sync::keep(sl, chat, message, false) {
            debug!("a pinned message of {chat}: {e:#}");
        }
        pinned.push((
            ts.to_string(),
            item.get("created").and_then(Value::as_i64).unwrap_or(0),
        ));
    }
    pinned
}

/// The messages pinned in a chat now, the latest pinned first: (id, its line).
pub async fn pins(sl: &Arc<Sl>, chat: &str) -> Result<Vec<(String, String)>> {
    if chat.starts_with('~') {
        return Ok(Vec::new());
    }
    let answer = sl.api()?.call("pins.list", &[("channel", chat)]).await?;
    let pinned = pinned_of(sl, chat, &answer);
    for (held, _) in sl.store.pins(chat)? {
        if !pinned.iter().any(|(id, _)| *id == held) {
            sl.store.set_pin(chat, &held, 0, 0)?;
        }
    }
    for (id, at) in &pinned {
        sl.store.set_pin(chat, id, PINNED_UNTIL, *at)?;
    }
    sl.store.pins(chat)
}

/// Slack says a message was pinned or unpinned (`pin_added`, `pin_removed`).
pub fn on_pin(sl: &Sl, event: &Value, added: bool) {
    let item = &event["item"];
    let chat = [event.get("channel_id"), item.get("channel")]
        .into_iter()
        .flatten()
        .find_map(Value::as_str)
        .unwrap_or_default();
    let Some(ts) = item.pointer("/message/ts").and_then(Value::as_str) else {
        return;
    };
    if chat.is_empty() {
        return;
    }
    let until = if added { PINNED_UNTIL } else { 0 };
    let at = event
        .get("event_ts")
        .and_then(Value::as_str)
        .map_or_else(super::now, sync::seconds);
    if let Err(e) = sl.store.set_pin(chat, ts, until, at) {
        debug!("a pin in {chat}: {e}");
    }
}

/// Saves a message for later (the shell's Star), or no longer.
pub async fn star(sl: &Arc<Sl>, chat: &str, message: &str, starred: bool) -> Result<()> {
    let api = sl.api()?;
    let saved = if starred { "saved.add" } else { "saved.delete" };
    let done = api
        .call(
            saved,
            &[("item_type", "message"), ("item_id", chat), ("ts", message)],
        )
        .await;
    match done {
        Ok(_) => {}
        Err(e) if e.is::<Unavailable>() => {
            let stars = if starred { "stars.add" } else { "stars.remove" };
            match api
                .call(stars, &[("channel", chat), ("timestamp", message)])
                .await
            {
                Ok(_) => {}
                Err(e) if is_code(&e, "already_starred") || is_code(&e, "not_starred") => {}
                Err(e) => return Err(e),
            }
        }
        Err(e)
            if is_code(&e, "already_saved")
                || is_code(&e, "not_saved")
                || (is_code(&e, "item_not_found") && !starred) => {}
        Err(e) => return Err(e),
    }
    sl.store.set_starred(chat, message, starred)?;
    sl.announce(chat, message).await;
    Ok(())
}

/// The saved messages `saved.list` names: (chat, message).
pub fn saved_of(answer: &Value) -> Vec<(String, String)> {
    answer
        .get("saved_items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.get("item_type").and_then(Value::as_str) == Some("message"))
        .filter(|item| {
            !matches!(
                item.get("state").and_then(Value::as_str),
                Some("completed" | "archived")
            )
        })
        .filter(|item| item.get("is_archived").and_then(Value::as_bool) != Some(true))
        .filter_map(|item| {
            let chat = item.get("item_id").and_then(Value::as_str)?;
            let ts = item.get("ts").and_then(Value::as_str)?;
            Some((chat.to_string(), ts.to_string()))
        })
        .collect()
}

/// Marks the saved messages held here as starred.
pub async fn load_saved(sl: &Arc<Sl>) {
    let answer = match sl.api() {
        Ok(api) => api.call("saved.list", &[("count", SAVED_ASKED)]).await,
        Err(_) => return,
    };
    match answer {
        Ok(answer) => {
            for (chat, ts) in saved_of(&answer) {
                let _ = sl.store.set_starred(&chat, &ts, true);
            }
        }
        Err(e) => info!("saved for later: {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use serde_json::json;

    #[test]
    fn saved_items_name_their_messages() {
        let answer = json!({"ok": true, "saved_items": [
            {"item_id": "C1", "item_type": "message", "ts": "100.000001", "state": "in_progress", "date_created": 5},
            {"item_id": "C1", "item_type": "message", "ts": "101.000001", "state": "completed"},
            {"item_id": "F1", "item_type": "file"},
            {"item_id": "D1", "item_type": "message", "ts": "102.000001"},
            {"item_id": "D1", "item_type": "message", "ts": "103.000001", "state": "in_progress", "is_archived": true},
        ]});
        assert_eq!(
            saved_of(&answer),
            [
                ("C1".to_string(), "100.000001".to_string()),
                ("D1".to_string(), "102.000001".to_string())
            ]
        );
    }

    #[test]
    fn pins_from_the_list_and_the_socket() {
        let sl = Sl::for_tests(Store::in_memory().unwrap());
        sync::describe(
            &sl,
            &json!({"id": "C1", "name": "general", "is_member": true, "created": 10}),
        )
        .unwrap();
        let answer = json!({"ok": true, "items": [{"type": "message", "created": 300, "created_by": "U1", "channel": "C1",
            "message": {"type": "message", "user": "U1", "text": "the plan", "ts": "100.000001"}}]});
        assert_eq!(
            pinned_of(&sl, "C1", &answer),
            [("100.000001".to_string(), 300)]
        );
        sl.store
            .set_pin("C1", "100.000001", PINNED_UNTIL, 300)
            .unwrap();
        assert_eq!(
            sl.store.pins("C1").unwrap(),
            [("100.000001".to_string(), "the plan".to_string())]
        );
        on_pin(
            &sl,
            &json!({"type": "pin_removed", "channel_id": "C1", "item": {"type": "message", "message": {"ts": "100.000001"}}}),
            false,
        );
        assert!(sl.store.pins("C1").unwrap().is_empty());
    }
}
