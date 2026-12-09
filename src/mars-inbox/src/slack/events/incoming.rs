use crate::clock::unix_now;
use std::sync::Arc;

use log::warn;
use serde_json::Value;

use crate::lock::lock;
use crate::slack::notes::{self, Judged, Myself, Naming, Note};
use crate::slack::sync::{self, Incoming};
use crate::slack::{self, Sl, people, text};
use crate::store;

use super::activity_row::add_activity;
use crate::clock::whole_secs;
use std::time::Duration;

const FRESH_FOR: Duration = Duration::from_mins(2);

struct Heard<'a> {
    chat: &'a str,
    kind: &'a str,
    kept: &'a Incoming,
    judged: Judged,
    names_me: bool,
    fresh: bool,
}

fn title(sl: &Sl, chat: &str, kind: &str) -> String {
    let name = sl.chat_title(chat);
    if matches!(kind, "channel" | "private") {
        format!("#{name}")
    } else {
        name
    }
}

async fn ensure_known(sl: &Arc<Sl>, chat: &str) {
    if !sl.store.kind(chat).is_empty() || chat.starts_with('~') {
        return;
    }
    let Ok(api) = sl.api() else { return };
    match api.call("conversations.info", &[("channel", chat)]).await {
        Ok(answer) => {
            if let Some(conversation) = answer.get("channel")
                && sync::describe(sl, conversation).is_some()
            {
                sync::apply_prefs(sl);
                if let Some(person) = lock(&sl.dm_people).get(chat).cloned() {
                    let sl = Arc::clone(sl);
                    tokio::spawn(async move { people::want(&sl, vec![person]).await });
                }
            }
        }
        Err(e) => warn!("what {chat} is: {e:#}"),
    }
}

fn keep_new(sl: &Sl, chat: &str, message: &Value) -> Option<Incoming> {
    match sync::keep(sl, chat, message, true) {
        Ok(Some((incoming, true))) => Some(incoming),
        Ok(_) => None,
        Err(e) => {
            warn!("keeping a message of {chat}: {e:#}");
            None
        }
    }
}

pub(super) async fn incoming(sl: &Arc<Sl>, chat: &str, message: &Value) {
    ensure_known(sl, chat).await;
    let Some(kept) = keep_new(sl, chat, message) else {
        return;
    };
    slack::emoji_wanted(sl, message);
    if kept.sender.starts_with(['U', 'W']) {
        let (sl, sender) = (Arc::clone(sl), kept.sender.clone());
        tokio::spawn(async move { people::want(&sl, vec![sender]).await });
    }
    sl.announce(chat, &kept.id).await;
    if !kept.parent.is_empty() {
        sl.announce(chat, &kept.parent).await;
    }
    if kept.from_me {
        sl.notes.forget(&notes::key(chat, &kept.parent)).await;
        if !kept.parent.is_empty() {
            sync::threads_changed(sl).await;
        }
        sl.chat_changed(chat).await;
        return;
    }
    if kept.kind == "notice" {
        sl.chat_changed(chat).await;
        return;
    }
    let kind = sl.store.kind(chat);
    let read = text::read_message(message, &sl.names());
    let (judged, names_me) = judge(sl, chat, &kind, &read.mention_ids, &read.text);
    let heard = Heard {
        chat,
        kind: &kind,
        kept: &kept,
        judged,
        names_me,
        fresh: unix_now() - kept.ts < whole_secs(FRESH_FOR),
    };
    hear_in_chat(sl, &heard).await;
    if !kept.parent.is_empty() {
        hear_in_replies(sl, &heard).await;
    }
}

fn judge(sl: &Sl, chat: &str, kind: &str, mention_ids: &[String], text: &str) -> (Judged, bool) {
    let prefs = lock(&sl.prefs).clone();
    let groups = lock(&sl.my_groups).clone();
    let me = sl.me_id();
    let names_me = mention_ids
        .iter()
        .any(|id| *id == me || groups.contains(id));
    let naming = Naming {
        ids: mention_ids,
        text,
    };
    (
        notes::judge(
            &prefs,
            chat,
            kind,
            &naming,
            &Myself {
                id: &me,
                groups: &groups,
            },
        ),
        names_me,
    )
}

async fn hear_in_chat(sl: &Arc<Sl>, heard: &Heard<'_>) {
    let Heard {
        chat, kind, kept, ..
    } = *heard;
    if heard.judged.for_you {
        add_activity(sl, chat, kept, "mention", "").await;
    }
    if kept.parent.is_empty() || kept.in_chat {
        if heard.judged.for_you {
            sl.store.set_mentioned(chat).ok();
        }
        sl.chat_changed(chat).await;
        if heard.judged.notifies && heard.fresh && !sl.on_screen(chat) {
            notify(sl, chat, "", kind, kept).await;
        }
    }
}

async fn hear_in_replies(sl: &Arc<Sl>, heard: &Heard<'_>) {
    let Heard {
        chat, kind, kept, ..
    } = *heard;
    let parent = kept.parent.as_str();
    let was_followed = sl
        .store
        .replies_of(chat, parent)
        .is_some_and(|r| r.following);
    let theirs_to_mine = sl
        .store
        .message(chat, parent)
        .ok()
        .flatten()
        .is_some_and(|p| p.me);
    let followed = was_followed || (heard.judged.for_you && heard.names_me);
    if followed && !was_followed {
        follow_for_mention(sl, chat, parent);
    }
    if heard.judged.for_you {
        sl.store.set_replies_mentioned(chat, parent).ok();
    } else if theirs_to_mine {
        add_activity(sl, chat, kept, "reply", "").await;
    }
    if followed {
        list_on_threads(sl, chat, kept).await;
    }
    let muted = lock(&sl.prefs).muted(chat);
    let wanted = (was_followed && !muted) || (heard.judged.for_you && heard.judged.notifies);
    if wanted && heard.fresh && !kept.in_chat && !sl.on_screen_replies(chat, parent) {
        notify(sl, chat, parent, kind, kept).await;
    }
}

async fn list_on_threads(sl: &Arc<Sl>, chat: &str, kept: &Incoming) {
    let line = format!("{}: {}", sl.chat_title(chat), store::preview(&kept.text));
    sl.store.set_last(sync::THREADS, kept.ts, &line).ok();
    sync::threads_changed(sl).await;
    sl.chat_changed(chat).await;
}

fn follow_for_mention(sl: &Sl, chat: &str, parent: &str) {
    let replies = sl.store.replies_of(chat, parent).unwrap_or_default();
    let done = sl.store.set_following(chat, parent, true).and_then(|()| {
        sl.store
            .set_replies_read(chat, parent, &replies.read_ts, replies.unread + 1)
    });
    if let Err(e) = done {
        warn!("following replies in {chat}: {e}");
    }
}

async fn notify(sl: &Sl, chat: &str, parent: &str, kind: &str, kept: &Incoming) {
    let name = if kept.sender_name.is_empty() || kept.sender.starts_with(['U', 'W']) {
        sl.person_name(&kept.sender)
    } else {
        kept.sender_name.clone()
    };
    let text = store::preview(&kept.text);
    let line = if kind == "dm" && parent.is_empty() {
        text
    } else {
        format!(
            "{}: {text}",
            name.split_whitespace().next().unwrap_or(&name)
        )
    };
    let mut title = title(sl, chat, kind);
    if !parent.is_empty() {
        title = format!("{title} · replies");
    }
    let picture = if kind == "dm" {
        let file = people::picture(sl, &kept.sender);
        (!file.is_empty()).then(|| file.into())
    } else {
        None
    };
    notes::show(
        sl,
        chat,
        parent,
        Note {
            title: &title,
            line,
            picture,
        },
    )
    .await;
}
