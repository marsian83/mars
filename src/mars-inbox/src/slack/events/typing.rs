use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::bus::Activity;
use crate::lock::lock;
use crate::slack::{Sl, people};

use super::field;

const TYPING_FOR: Duration = Duration::from_secs(6);

pub(super) async fn on_typing(sl: &Arc<Sl>, event: &Value) {
    let (chat, who, parent) = (
        field(event, "channel"),
        field(event, "user"),
        field(event, "thread_ts"),
    );
    if chat.is_empty() || who.is_empty() || who == sl.me_id() {
        return;
    }
    let on_screen = if parent.is_empty() {
        sl.on_screen(chat)
    } else {
        sl.on_screen_replies(chat, parent)
    };
    if !on_screen {
        return;
    }
    let Some(bus) = sl.bus.get() else { return };
    let name = sl.people.name(who);
    if name.is_none() {
        let (sl, unknown) = (Arc::clone(sl), vec![who.to_string()]);
        tokio::spawn(async move { people::want(&sl, unknown).await });
    }
    let name = name.unwrap_or_default();
    let picture = people::picture(sl, who);
    let activity = Activity {
        parent: parent.to_string(),
        person: who.to_string(),
        name,
        what: "typing".to_string(),
        picture,
    };
    bus.activity(chat, activity).await;
    let key = (chat.to_string(), parent.to_string(), who.to_string());
    let turn = {
        let mut turns = lock(&sl.typing_turns);
        let turn = turns.entry(key.clone()).or_default();
        *turn += 1;
        *turn
    };
    let sl = Arc::clone(sl);
    tokio::spawn(async move {
        tokio::time::sleep(TYPING_FOR).await;
        let latest = lock(&sl.typing_turns).get(&key).copied() == Some(turn);
        if latest && let Some(bus) = sl.bus.get() {
            let stopped = Activity {
                parent: key.1,
                person: key.2,
                ..Activity::default()
            };
            bus.activity(&key.0, stopped).await;
        }
    });
}
