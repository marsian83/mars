//! Replies (Slack calls them a thread): the conversation under one message, fetched whole
//! when it's opened (`conversations.replies`, a few pages at most), answered (`thread_ts`,
//! and `reply_broadcast` to send it to the chat too), followed or not
//! (`subscriptions.thread.add`/`remove`), read (`subscriptions.thread.mark`). The ones you
//! follow are the Threads row (`subscriptions.thread.getView`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use log::{info, warn};
use serde_json::Value;

use super::api::Unavailable;
use super::sync::{self, THREADS};
use super::{Sl, notes, people};

const PAGES: usize = 5;
/// Followed replies read at start: the newest ones, a page or two.
const FOLLOWED_PAGES: usize = 2;
/// A message's replies aren't fetched again sooner than this.
const AGAIN_AFTER: Duration = Duration::from_secs(30);

/// A message's replies, all of them (up to a few pages), into the store.
pub async fn fetch(sl: &Arc<Sl>, chat: &str, parent: &str) -> Result<()> {
    let api = sl.api()?;
    let mut cursor = String::new();
    let mut wanted = Vec::new();
    for _ in 0..PAGES {
        let mut form = vec![("channel", chat), ("ts", parent), ("limit", "200")];
        if !cursor.is_empty() {
            form.push(("cursor", &cursor));
        }
        let page = api.call("conversations.replies", &form).await?;
        for message in page
            .get("messages")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            match sync::keep(sl, chat, message, false) {
                Ok(Some((incoming, _))) => wanted.push(incoming.sender),
                Ok(None) => {}
                Err(e) => warn!("keeping a reply in {chat}: {e:#}"),
            }
            super::emoji_wanted(sl, message);
        }
        cursor = page
            .pointer("/response_metadata/next_cursor")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if cursor.is_empty() {
            break;
        }
    }
    let sl = sl.clone();
    tokio::spawn(async move { people::want(&sl, wanted).await });
    Ok(())
}

/// The shell asks for a message's replies: when the store holds fewer than Slack said
/// there are (or not the message itself), they are fetched first.
pub async fn listing(sl: &Arc<Sl>, chat: &str, parent: &str, before: i64) -> Result<()> {
    if before > 0 || chat.starts_with('~') {
        return Ok(());
    }
    let held_parent = sl.store.message(chat, parent)?.is_some();
    let count = sl.store.replies_of(chat, parent).map_or(0, |r| r.count);
    if held_parent && sl.store.held_replies(chat, parent) >= count {
        return Ok(());
    }
    {
        let mut fetched = sl.replies_fetched.lock().unwrap();
        let key = (chat.to_string(), parent.to_string());
        if fetched
            .get(&key)
            .is_some_and(|at| at.elapsed() < AGAIN_AFTER)
        {
            return Ok(());
        }
        fetched.insert(key, Instant::now());
    }
    fetch(sl, chat, parent).await
}

/// Sends `text` among `parent`'s replies (and to the chat too with `in_chat`); its id.
pub async fn send(
    sl: &Arc<Sl>,
    chat: &str,
    parent: &str,
    text: &str,
    in_chat: bool,
) -> Result<String> {
    let written = super::text::write(text, &sl.channels());
    let mut form = vec![
        ("channel", chat),
        ("text", written.as_str()),
        ("link_names", "true"),
        ("unfurl_links", "true"),
    ];
    if !parent.is_empty() {
        form.push(("thread_ts", parent));
        if in_chat {
            form.push(("reply_broadcast", "true"));
        }
    }
    let sent = sl.api()?.call("chat.postMessage", &form).await?;
    let ts = sent
        .get("ts")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if let Some(mut message) = sent.get("message").cloned() {
        if message.get("ts").is_none() {
            message["ts"] = Value::String(ts.clone());
        }
        if !parent.is_empty() && message.get("thread_ts").is_none() {
            message["thread_ts"] = Value::String(parent.to_string());
        }
        if sync::keep(sl, chat, &message, true)?.is_some_and(|(_, added)| added) {
            sl.announce(chat, &ts).await;
        }
    }
    if !parent.is_empty() {
        // (Slack follows a message's replies for whoever answers among them)
        sl.store.set_following(chat, parent, true)?;
        sl.announce(chat, parent).await;
        sync::threads_changed(sl).await;
        sl.chat_changed(chat).await;
    }
    sl.notes.forget(&notes::key(chat, parent)).await;
    Ok(ts)
}

pub async fn follow(sl: &Arc<Sl>, chat: &str, parent: &str, on: bool) -> Result<()> {
    let method = if on {
        "subscriptions.thread.add"
    } else {
        "subscriptions.thread.remove"
    };
    match sl
        .api()?
        .call(method, &[("channel", chat), ("thread_ts", parent)])
        .await
    {
        Ok(_) => {}
        Err(e) if e.is::<Unavailable>() => {
            bail!("this workspace doesn't let replies be followed from here")
        }
        Err(e) => return Err(e),
    }
    sl.store.set_following(chat, parent, on)?;
    sl.announce(chat, parent).await;
    sync::threads_changed(sl).await;
    sl.chat_changed(chat).await;
    Ok(())
}

/// Marks a message's replies read up to the newest held, on Slack too where they're followed.
pub async fn mark_read(sl: &Arc<Sl>, chat: &str, parent: &str) -> Result<()> {
    let newest = sl
        .store
        .newest_reply(chat, parent)
        .map(|(id, _)| id)
        .unwrap_or_else(|| parent.to_string());
    let following = sl
        .store
        .replies_of(chat, parent)
        .is_some_and(|r| r.following);
    if following {
        let marked = sl
            .api()?
            .call(
                "subscriptions.thread.mark",
                &[
                    ("channel", chat),
                    ("thread_ts", parent),
                    ("ts", &newest),
                    ("read", "1"),
                ],
            )
            .await;
        match marked {
            Ok(_) => {}
            Err(e) if e.is::<Unavailable>() => info!("replies are read here only: {e}"),
            Err(e) => return Err(e),
        }
    }
    sl.store.set_replies_read(chat, parent, &newest, 0)?;
    sl.notes.forget(&notes::key(chat, parent)).await;
    sl.announce(chat, parent).await;
    sync::threads_changed(sl).await;
    sl.chat_changed(chat).await;
    Ok(())
}

/// The replies you follow, the newest first (a page or two), into the store and the
/// Threads row.
pub async fn followed(sl: &Arc<Sl>) -> Result<()> {
    let api = sl.api()?;
    let mut current = String::new();
    for _ in 0..FOLLOWED_PAGES {
        let mut form = vec![("limit", "20")];
        if !current.is_empty() {
            form.push(("current_ts", &current));
        }
        let page = api.call("subscriptions.thread.getView", &form).await?;
        let threads = page
            .get("threads")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for thread in &threads {
            take_thread(sl, thread);
        }
        let last = threads
            .last()
            .and_then(|t| t.pointer("/root_msg/latest_reply"))
            .and_then(Value::as_str);
        match (last, page.get("has_more").and_then(Value::as_bool)) {
            (Some(last), Some(true)) => current = last.to_string(),
            _ => break,
        }
    }
    sync::threads_changed(sl).await;
    Ok(())
}

/// One followed message from the Threads view: it, its newest replies, how many are unread.
fn take_thread(sl: &Arc<Sl>, thread: &Value) {
    let Some(root) = thread.get("root_msg") else {
        return;
    };
    let text = |v: Option<&Value>| v.and_then(Value::as_str).unwrap_or_default().to_string();
    let chat = [
        text(root.get("channel")),
        text(thread.get("channel_id")),
        text(thread.get("channel")),
    ]
    .into_iter()
    .find(|c| !c.is_empty())
    .unwrap_or_default();
    let parent = text(root.get("ts"));
    if chat.is_empty() || parent.is_empty() {
        return;
    }
    let kept = (|| -> Result<()> {
        sync::keep(sl, &chat, root, false)?;
        sl.store.set_following(&chat, &parent, true)?;
        for reply in thread
            .get("latest_replies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            sync::keep(sl, &chat, reply, false)?;
        }
        if let Some(unread) = thread.get("unread_replies").and_then(Value::as_array) {
            let read = text(root.get("last_read"));
            sl.store
                .set_replies_read(&chat, &parent, &read, unread.len() as u32)?;
        }
        Ok(())
    })();
    if let Err(e) = kept {
        warn!("a followed message in {chat}: {e:#}");
    }
}

/// Slack says replies were followed, unfollowed or read elsewhere (`thread_subscribed`,
/// `thread_unsubscribed`, `thread_marked`).
pub async fn on_subscription(sl: &Arc<Sl>, subscription: &Value, following: Option<bool>) {
    let text = |key: &str| {
        subscription
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let (chat, parent, read) = (text("channel"), text("thread_ts"), text("last_read"));
    if chat.is_empty() || parent.is_empty() {
        return;
    }
    let done = (|| -> Result<u32> {
        if let Some(on) = following {
            sl.store.set_following(&chat, &parent, on)?;
        }
        let mut unread = sl.store.replies_of(&chat, &parent).map_or(0, |r| r.unread);
        if !read.is_empty() {
            let newest = sl
                .store
                .newest_reply(&chat, &parent)
                .map(|(id, _)| id)
                .unwrap_or_default();
            let last = sl
                .store
                .replies_of(&chat, &parent)
                .map(|r| r.last_ts)
                .unwrap_or(0);
            unread = match subscription.get("unread_count").and_then(Value::as_u64) {
                Some(n) => n as u32,
                None if sync::later(&newest, &read) || last > sync::seconds(&read) => unread.max(1),
                None => 0,
            };
            sl.store.set_replies_read(&chat, &parent, &read, unread)?;
        }
        Ok(unread)
    })();
    match done {
        Ok(0) => sl.notes.forget(&notes::key(&chat, &parent)).await,
        Ok(_) => {}
        Err(e) => warn!("replies in {chat}: {e:#}"),
    }
    sl.announce(&chat, &parent).await;
    sync::threads_changed(sl).await;
    sl.chat_changed(&chat).await;
}

/// The Threads row as a conversation: the messages whose replies you follow, the ones with
/// something new last (at the bottom, where a conversation's newest is), each with the
/// chat it's in.
pub fn threads_list(sl: &Sl, before: i64, limit: u32) -> Vec<crate::store::Shown> {
    if before > 0 {
        return Vec::new();
    }
    let followed = sl.store.followed_replies(limit).unwrap_or_default();
    let mut shown = Vec::with_capacity(followed.len());
    for (chat, parent) in followed.into_iter().rev() {
        let Ok(Some(mut message)) = sl.store.message(&chat, &parent) else {
            continue;
        };
        sl.dress_in(&chat, &mut message);
        message.origin_name = sl.chat_title(&chat);
        message.origin = chat;
        shown.push(message);
    }
    shown
}

/// Whether `chat` is the Threads row.
pub fn is_threads(chat: &str) -> bool {
    chat == THREADS
}
