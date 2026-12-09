use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::lock::lock;
use crate::slack::Sl;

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
    bus.activity(chat, who, "typing").await;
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
            let (chat, _, who) = &key;
            bus.activity(chat, who, "").await;
        }
    });
}
