use serde_json::{Value, json};

use crate::slack::{Sl, sync};

use super::field;
use crate::store::ChatFacts;

pub(super) async fn on_joined(sl: &Sl, event: &Value) {
    if let Some(id) = event.get("channel").and_then(|c| sync::describe(sl, c)) {
        sync::apply_prefs(sl);
        sl.chat_changed(&id).await;
    }
}

pub(super) async fn on_opened(sl: &Sl, event: &Value, direct: bool) {
    let chat = field(event, "channel");
    let user = field(event, "user");
    let described = if direct {
        json!({"id": chat, "is_im": true, "user": user})
    } else {
        json!({"id": chat, "is_mpim": true})
    };
    if sl.store.chat(chat).ok().flatten().is_none() && sync::describe(sl, &described).is_some() {
        sl.chat_changed(chat).await;
    }
}

pub(super) async fn on_removed(sl: &Sl, event: &Value) {
    let chat = match event.get("channel") {
        Some(Value::Object(c)) => c.get("id").and_then(Value::as_str).unwrap_or_default(),
        _ => field(event, "channel"),
    };
    if !chat.is_empty() && sl.store.delete_chat(chat).is_ok() {
        sl.notes.forget(chat).await;
        sl.chat_changed(chat).await;
        if let Some(bus) = sl.bus.get() {
            bus.history("").await;
        }
    }
}

pub(super) async fn on_renamed(sl: &Sl, event: &Value) {
    let channel = &event["channel"];
    let (chat, name) = (field(channel, "id"), field(channel, "name"));
    if !chat.is_empty()
        && sl
            .store
            .describe_chat(chat, true, ChatFacts::named(Some(name)))
            .is_ok()
    {
        sl.chat_changed(chat).await;
    }
}
