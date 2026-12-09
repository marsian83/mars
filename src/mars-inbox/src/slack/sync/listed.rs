use anyhow::Result;
use log::warn;

use crate::slack::Sl;
use crate::store::ChatFacts;

const THREADS_PINNED: i64 = 4_000_000_001;
const ACTIVITY_PINNED: i64 = 4_000_000_000;
const SCHEDULED_PINNED: i64 = 3_999_999_999;
pub(in crate::slack) const THREADS: &str = "~threads";
pub(in crate::slack) const ACTIVITY: &str = "~activity";
pub(in crate::slack) const SCHEDULED: &str = "~scheduled";

pub(in crate::slack) fn listed_elsewhere(sl: &Sl) -> Result<()> {
    let chats = [
        (THREADS, "Threads", "threads", THREADS_PINNED),
        (ACTIVITY, "Activity", "activity", ACTIVITY_PINNED),
        (SCHEDULED, "Scheduled", "scheduled", SCHEDULED_PINNED),
    ];
    for (id, name, kind, pinned) in chats {
        sl.store.describe_chat(
            id,
            true,
            ChatFacts {
                name: Some(name),
                muted_until: Some(0),
                archived: Some(false),
                ..ChatFacts::default()
            },
        )?;
        sl.store.set_kind(id, kind, true)?;
        sl.store.set_pinned(id, true, pinned)?;
        if id != SCHEDULED && sl.store.chat(id)?.is_some_and(|chat| chat.ts == 0) {
            sl.store.set_last(id, 1, "")?;
        }
    }
    sl.store.set_loud(THREADS, true)?;
    sl.store.set_stranger(ACTIVITY, true)?;
    sl.store.set_stranger(SCHEDULED, true)?;
    Ok(())
}

pub(in crate::slack) async fn threads_changed(sl: &Sl) {
    let (unread, mentioned) = sl.store.unread_replies();
    let done = if unread == 0 {
        sl.store.set_read(THREADS)
    } else {
        sl.store
            .describe_chat(THREADS, true, ChatFacts::unread(unread))
            .and_then(|()| sl.store.set_mention(THREADS, mentioned))
    };
    if let Err(e) = done {
        warn!("counting Threads: {e}");
    }
    sl.chat_changed(THREADS).await;
}
