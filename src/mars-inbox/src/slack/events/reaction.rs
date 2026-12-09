use crate::clock;
use std::sync::Arc;

use serde_json::Value;

use crate::slack::reactions::ReactionChange;
use crate::slack::{Sl, reactions, sync};

use super::activity_row::add_activity;
use super::field;

pub(super) async fn on_reaction(sl: &Arc<Sl>, event: &Value, added: bool) {
    let item = &event["item"];
    if field(item, "type") != "message" {
        return;
    }
    let (chat, ts, name, user) = (
        field(item, "channel"),
        field(item, "ts"),
        field(event, "reaction"),
        field(event, "user"),
    );
    if chat.is_empty() || ts.is_empty() || name.is_empty() {
        return;
    }
    reactions::changed(sl, chat, ts, &ReactionChange { name, user, added }).await;
    let me = sl.me_id();
    if added && field(event, "item_user") == me && user != me {
        let reaction = ReactionActivity {
            chat,
            ts,
            name,
            user,
        };
        add_reaction_activity(sl, event, &reaction, &me).await;
    }
}

struct ReactionActivity<'a> {
    chat: &'a str,
    ts: &'a str,
    name: &'a str,
    user: &'a str,
}

async fn add_reaction_activity(sl: &Sl, event: &Value, reaction: &ReactionActivity<'_>, me: &str) {
    let ReactionActivity {
        chat,
        ts,
        name,
        user,
    } = *reaction;
    let Ok(Some((Some(raw), _))) = sl.store.raw(chat, ts) else {
        return;
    };
    let Ok(message) = serde_json::from_slice::<Value>(&raw) else {
        return;
    };
    let Some(mut kept) = sync::read(&message, me, &sl.names()) else {
        return;
    };
    kept.sender = user.to_string();
    kept.sender_name = sl.person_name(user);
    kept.ts = event
        .get("event_ts")
        .and_then(Value::as_str)
        .map_or_else(clock::unix_now, sync::seconds);
    add_activity(sl, chat, &kept, "reaction", name).await;
}
