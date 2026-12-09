use crate::clock::unix_now;
use anyhow::Result;
use serde_json::Value;

use crate::slack::{Sl, huddles};
use crate::store::{Message, Thread, ThreadSummary, status};

use super::incoming::{Incoming, Summary, read};
use super::times::{later, seconds};

pub(in crate::slack) fn keep(
    sl: &Sl,
    chat: &str,
    message: &Value,
    live: bool,
) -> Result<Option<(Incoming, bool)>> {
    let me = sl.me_id();
    let Some(incoming) = read(message, &me, &sl.names()) else {
        return Ok(None);
    };
    huddles::from_message(sl, chat, message, unix_now());
    let is_group = sl.store.kind(chat) != "dm";
    let kept = Message {
        chat,
        id: &incoming.id,
        sender: &incoming.sender,
        sender_name: &incoming.sender_name,
        from_me: incoming.from_me,
        ts: incoming.ts,
        kind: incoming.kind,
        text: &incoming.text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&incoming.raw),
    };
    let added = if incoming.parent.is_empty() {
        sl.store.add_message(kept, is_group, live)?
    } else {
        sl.store.add_reply(
            kept,
            Thread {
                parent: &incoming.parent,
                in_chat: incoming.in_chat,
            },
            is_group,
            live,
        )?
    };
    if !added {
        sl.store.set_raw(chat, &incoming.id, &incoming.raw)?;
    }
    if let Some(summary) = &incoming.summary {
        keep_summary(sl, chat, &incoming.id, summary)?;
    }
    Ok(Some((incoming, added)))
}

fn keep_summary(sl: &Sl, chat: &str, parent: &str, summary: &Summary) -> Result<()> {
    sl.store.set_replies(
        chat,
        parent,
        ThreadSummary {
            count: summary.count,
            last_ts: seconds(&summary.last),
            repliers: &summary.repliers,
            following: summary.following,
        },
    )?;
    let following = summary.following.unwrap_or_else(|| {
        sl.store
            .replies_of(chat, parent)
            .is_some_and(|r| r.following)
    });
    if following && !summary.last_read.is_empty() {
        let unread = if later(&summary.last, &summary.last_read) {
            sl.store
                .replies_of(chat, parent)
                .map_or(1, |r| r.unread.max(1))
        } else {
            0
        };
        sl.store
            .set_replies_read(chat, parent, &summary.last_read, unread)?;
    }
    Ok(())
}
