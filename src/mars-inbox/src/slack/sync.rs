//! The workspace into the store: its chats (channels you joined, DMs, group DMs), how much of
//! each is unread, the sidebar's sections, the workspace's emoji, and messages, the newest
//! pages of the chats with something unread at first and the rest as they're opened.
//!
//! First connect: `client.userBoot` (else `users.conversations`, a few pages at most),
//! `client.counts`, `users.channelSections.list`, `emoji.list`. After a reconnect that wasn't
//! quick, only what moved: `client.counts`, then each chat whose newest message is newer
//! than ours, at most 20 of them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::Result;
use log::{info, warn};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::api::Unavailable;
use super::notes::Prefs;
use super::{Sl, people, replies, text};
use crate::store::{self, Chat, Message, status};

/// Chats whose newest page is fetched at first (those with something unread, the newest first).
const WARM_CHATS: usize = 15;
const WARM_PAGE: u32 = 30;
/// Chats caught up after a slow reconnect; the rest when opened.
const CATCH_UP_CHATS: usize = 20;
/// Pages read of what a chat got since the newest held.
const AFTER_PAGES: usize = 4;
/// Pages of `users.conversations` read when userBoot isn't open to the workspace.
const CONVERSATION_PAGES: usize = 5;
/// Where the listed-elsewhere chats sort: pinned first, Threads above Activity.
const THREADS_PINNED: i64 = 4_000_000_001;
const ACTIVITY_PINNED: i64 = 4_000_000_000;
const SCHEDULED_PINNED: i64 = 3_999_999_999;
pub const THREADS: &str = "~threads";
pub const ACTIVITY: &str = "~activity";
pub const SCHEDULED: &str = "~scheduled";
/// The kinds of chat Slack's are.
pub const KINDS: [&str; 4] = ["channel", "private", "dm", "group-dm"];

/// Slack's time ("1700000000.000100") in seconds.
pub fn seconds(ts: &str) -> i64 {
    ts.split('.')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Slack's time as (seconds, microseconds), to put times in order.
pub fn ts_key(ts: &str) -> (i64, i64) {
    let (s, us) = ts.split_once('.').unwrap_or((ts, "0"));
    (
        s.parse().unwrap_or(0),
        format!("{us:0<6}")
            .get(..6)
            .and_then(|us| us.parse().ok())
            .unwrap_or(0),
    )
}

/// `a` is after `b`.
pub fn later(a: &str, b: &str) -> bool {
    ts_key(a) > ts_key(b)
}

/// The time just before `ts` (a microsecond), to mark the message at `ts` unread.
pub fn just_before(ts: &str) -> String {
    let (s, us) = ts_key(ts);
    let total = s * 1_000_000 + us - 1;
    format!("{}.{:06}", total / 1_000_000, total % 1_000_000)
}

/// What a message's replies are, as Slack tells on the message itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    pub count: u32,
    pub last: String,
    pub repliers: Vec<String>,
    pub following: Option<bool>,
    pub last_read: String,
}

/// A message as the store keeps it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Incoming {
    pub id: String,
    pub ts: i64,
    pub sender: String,
    pub sender_name: String,
    pub from_me: bool,
    pub kind: &'static str,
    pub text: String,
    pub parent: String,
    pub in_chat: bool,
    pub raw: Vec<u8>,
    pub summary: Option<Summary>,
}

/// Messages about the chat (joins, topics, pins): lines, never unread.
const NOTICES: [&str; 25] = [
    "channel_join",
    "channel_leave",
    "channel_topic",
    "channel_purpose",
    "channel_name",
    "channel_archive",
    "channel_unarchive",
    "group_join",
    "group_leave",
    "group_topic",
    "group_purpose",
    "group_name",
    "group_archive",
    "group_unarchive",
    "pinned_item",
    "unpinned_item",
    "bot_add",
    "bot_remove",
    "channel_convert_to_private",
    "channel_convert_to_public",
    "channel_posting_permissions",
    "huddle_thread",
    "sh_room_created",
    "reminder_add",
    "app_conversation_join",
];

/// What a file message is called before its words: the first file's title or name, else its
/// kind. "" for a message that is not a file.
fn file_label(files: &[Value], kind: &str) -> String {
    let fallback = match kind {
        "image" => "Photo",
        "video" => "Video",
        "voice" => "Voice message",
        "audio" => "Audio",
        "document" => "File",
        _ => return String::new(),
    };
    let file = files.first();
    let name = |key: &str| {
        file.and_then(|f| f.get(key))
            .and_then(Value::as_str)
            .filter(|n| !n.is_empty())
    };
    name("title")
        .or_else(|| name("name"))
        .unwrap_or(fallback)
        .to_string()
}

/// A message with no words of its own, as its first attachment reads.
fn attachment_words(message: &Value, names: &dyn text::Names) -> String {
    message
        .get("attachments")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|attachment| {
            ["fallback", "text", "title"].iter().find_map(|key| {
                attachment
                    .get(*key)
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty())
            })
        })
        .map(|t| text::read_mrkdwn(t, names).text)
        .unwrap_or_default()
}

/// Of a message's files, what the store's kind is: by the first that is still there.
fn kind_of_files(files: &[Value]) -> Option<&'static str> {
    let file = files.iter().find(|f| {
        !matches!(
            f.get("mode").and_then(Value::as_str),
            Some("tombstone" | "hidden_by_limit")
        )
    })?;
    let mime = file
        .get("mimetype")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(
        if file.get("subtype").and_then(Value::as_str) == Some("slack_audio") {
            "voice"
        } else if mime.starts_with("image/") {
            "image"
        } else if mime.starts_with("video/") {
            "video"
        } else if mime.starts_with("audio/") {
            "audio"
        } else {
            "document"
        },
    )
}

/// What of a message's JSON is kept: what is shown, and what fetches its files. A file's
/// many thumbnail sizes, an unfurl's extras and the like are left out.
pub fn trim(message: &Value) -> Value {
    const KEPT: [&str; 22] = [
        "type",
        "subtype",
        "ts",
        "thread_ts",
        "user",
        "bot_id",
        "username",
        "text",
        "blocks",
        "reactions",
        "edited",
        "reply_count",
        "reply_users",
        "latest_reply",
        "subscribed",
        "last_read",
        "bot_profile",
        "icons",
        "files",
        "attachments",
        "user_profile",
        "app_id",
    ];
    const FILE: [&str; 17] = [
        "id",
        "name",
        "title",
        "mimetype",
        "filetype",
        "size",
        "url_private",
        "url_private_download",
        "original_w",
        "original_h",
        "duration_ms",
        "subtype",
        "mode",
        "thumb_360",
        "thumb_360_w",
        "thumb_360_h",
        "transcription",
    ];
    const ATTACHMENT: [&str; 14] = [
        "fallback",
        "title",
        "title_link",
        "text",
        "pretext",
        "author_name",
        "from_url",
        "original_url",
        "image_url",
        "thumb_url",
        "service_name",
        "footer",
        "is_msg_unfurl",
        "image_width",
    ];
    let pick = |from: &Value, keys: &[&str]| -> Value {
        let mut out = serde_json::Map::new();
        for key in keys {
            if let Some(value) = from.get(*key) {
                out.insert((*key).to_string(), value.clone());
            }
        }
        Value::Object(out)
    };
    let mut kept = pick(message, &KEPT);
    if let Some(files) = message.get("files").and_then(Value::as_array) {
        kept["files"] = Value::Array(files.iter().map(|f| pick(f, &FILE)).collect());
    }
    if let Some(attachments) = message.get("attachments").and_then(Value::as_array) {
        kept["attachments"] = Value::Array(
            attachments
                .iter()
                .take(5)
                .map(|a| pick(a, &ATTACHMENT))
                .collect(),
        );
    }
    if let Some(profile) = message.get("user_profile") {
        kept["user_profile"] = pick(profile, &["display_name", "real_name", "image_72"]);
    }
    kept
}

/// A message's sender as the message itself names them (a bot's own name, the profile it
/// came with).
fn sender_name(message: &Value) -> String {
    let text = |path: &[&str]| {
        path.iter()
            .try_fold(message, |at, key| at.get(*key))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    [
        text(&["username"]),
        text(&["bot_profile", "name"]),
        text(&["user_profile", "display_name"]),
        text(&["user_profile", "real_name"]),
    ]
    .into_iter()
    .find(|name| !name.is_empty())
    .unwrap_or_default()
}

/// A message of Slack's (from history, a page of replies, or the socket) as the store keeps
/// it; None for what isn't one (the socket's notes about a message).
pub fn read(message: &Value, me: &str, names: &dyn text::Names) -> Option<Incoming> {
    let field = |key: &str| message.get(key).and_then(Value::as_str).unwrap_or_default();
    let id = field("ts").to_string();
    if id.is_empty() {
        return None;
    }
    let subtype = field("subtype");
    if matches!(
        subtype,
        "message_replied" | "message_changed" | "message_deleted"
    ) {
        return None;
    }
    let thread = field("thread_ts");
    let parent = if thread.is_empty() || thread == id {
        String::new()
    } else {
        thread.to_string()
    };
    let sender = [field("user"), field("bot_id")]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_default()
        .to_string();
    let files: &[Value] = message
        .get("files")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice);
    let kind = if subtype == "tombstone" {
        "deleted"
    } else if NOTICES.contains(&subtype) {
        "notice"
    } else {
        kind_of_files(files).unwrap_or("text")
    };
    let said = text::read_message(message, names).text;
    let label = file_label(files, kind);
    let words = if kind == "deleted" {
        "This message was deleted".to_string()
    } else if !label.is_empty() {
        store::labelled(&label, &said)
    } else if said.trim().is_empty() {
        attachment_words(message, names)
    } else {
        said
    };
    let count = message
        .get("reply_count")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u32;
    let summary =
        (parent.is_empty() && (count > 0 || message.get("latest_reply").is_some())).then(|| {
            Summary {
                count,
                last: field("latest_reply").to_string(),
                repliers: message
                    .get("reply_users")
                    .and_then(Value::as_array)
                    .map(|users| {
                        users
                            .iter()
                            .rev()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
                following: message.get("subscribed").and_then(Value::as_bool),
                last_read: field("last_read").to_string(),
            }
        });
    Some(Incoming {
        ts: seconds(&id),
        from_me: !me.is_empty() && field("user") == me,
        sender_name: sender_name(message),
        sender,
        kind,
        text: words,
        in_chat: subtype == "thread_broadcast" && !parent.is_empty(),
        parent,
        raw: serde_json::to_vec(&trim(message)).unwrap_or_default(),
        summary,
        id,
    })
}

/// Keeps a message in `chat`: a chat's own, or a reply among its parent's. Returns what was
/// read and whether it is new here (one held already has its kept JSON replaced: its
/// reactions, its replies' count).
pub fn keep(sl: &Sl, chat: &str, message: &Value, live: bool) -> Result<Option<(Incoming, bool)>> {
    let me = sl.me_id();
    let Some(incoming) = read(message, &me, &sl.names()) else {
        return Ok(None);
    };
    super::huddles::from_message(sl, chat, message, super::now());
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
        sl.store.add_message(&kept, is_group, live)?
    } else {
        sl.store
            .add_reply(&kept, &incoming.parent, incoming.in_chat, is_group, live)?
    };
    if !added {
        sl.store.set_raw(chat, &incoming.id, &incoming.raw)?;
    }
    if let Some(summary) = &incoming.summary {
        keep_summary(sl, chat, &incoming.id, summary)?;
    }
    Ok(Some((incoming, added)))
}

/// A message's replies as the message tells them; followed ones read up to `last_read`.
pub fn keep_summary(sl: &Sl, chat: &str, parent: &str, summary: &Summary) -> Result<()> {
    sl.store.set_replies(
        chat,
        parent,
        summary.count,
        seconds(&summary.last),
        &summary.repliers,
        summary.following,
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

/// A chat's time moved on to `ts` (s) without a message here to say so (Slack's counts).
fn bump(sl: &Sl, chat: &Chat, ts: i64) {
    if chat.ts < ts
        && let Err(e) = sl.store.set_last(&chat.id, ts, &chat.last)
    {
        warn!("{}: {e}", chat.id);
    }
}

/// A conversation as Slack describes it, into the store: its kind, name, person, members.
/// Returns its id; None for one not shown (archived, left).
pub fn describe(sl: &Sl, conversation: &Value) -> Option<String> {
    let id = conversation.get("id").and_then(Value::as_str)?.to_string();
    let flag = |key: &str| conversation.get(key).and_then(Value::as_bool);
    let user = conversation
        .get("user")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let is_im = flag("is_im") == Some(true) || (id.starts_with('D') && !user.is_empty());
    let is_mpim = flag("is_mpim") == Some(true);
    if flag("is_archived") == Some(true) || (!is_im && !is_mpim && flag("is_member") == Some(false))
    {
        if sl.store.chat(&id).ok().flatten().is_some() {
            let _ = sl.store.delete_chat(&id);
        }
        return None;
    }
    let kind = if is_im {
        "dm"
    } else if is_mpim {
        "group-dm"
    } else if flag("is_private") == Some(true) || flag("is_group") == Some(true) {
        "private"
    } else {
        "channel"
    };
    let name = conversation
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let result = (|| -> Result<()> {
        sl.store.describe_chat(
            &id,
            kind != "dm",
            (kind != "dm").then_some(name),
            None,
            None,
            None,
        )?;
        sl.store.set_kind(&id, kind, false)?;
        if let Some(n) = conversation.get("num_members").and_then(Value::as_u64) {
            sl.store.set_details(&id, None, None, Some(n as u32))?;
        }
        let ours = sl.store.meta("team").unwrap_or_default();
        if let Some(team) = super::orgs::shared_with(conversation, &ours) {
            sl.shared_with.lock().unwrap().insert(id.clone(), team);
        }
        if is_im {
            sl.store.set_details(&id, Some(user), None, None)?;
            sl.dm_people
                .lock()
                .unwrap()
                .insert(id.clone(), user.to_string());
            match sl.people.name(user) {
                Some(name) => sl.store.set_person(&id, Some(&name), None)?,
                None if user == "USLACKBOT" => sl.store.set_person(&id, Some("Slackbot"), None)?,
                None => {}
            }
        }
        if is_mpim {
            let members: Vec<String> = conversation
                .get("members")
                .and_then(Value::as_array)
                .map(|m| {
                    m.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            sl.group_dms
                .lock()
                .unwrap()
                .insert(id.clone(), (members, name.to_string()));
            name_group_dm(sl, &id);
        }
        if let Ok(Some(chat)) = sl.store.chat(&id) {
            let created = conversation
                .get("created")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let updated = conversation
                .get("updated")
                .and_then(Value::as_i64)
                .map_or(0, |ms| ms / 1000);
            bump(sl, &chat, created.max(updated).max(1));
        }
        Ok(())
    })();
    if let Err(e) = result {
        warn!("keeping chat {id}: {e:#}");
    }
    Some(id)
}

/// A group DM's name: its people's first names (you left out), else the handles in Slack's
/// own name for it ("mpdm-alice--frank--you-1").
pub fn name_group_dm(sl: &Sl, chat: &str) {
    let Some((members, slack_name)) = sl.group_dms.lock().unwrap().get(chat).cloned() else {
        return;
    };
    let me = sl.me_id();
    let firsts: Vec<String> = members
        .iter()
        .filter(|id| **id != me)
        .filter_map(|id| sl.people.get(id).map(|p| p.first_name().to_string()))
        .collect();
    let name = if !firsts.is_empty() && firsts.len() + 1 >= members.len() {
        firsts.join(", ")
    } else {
        let my_handle = sl
            .people
            .get(&me)
            .map(|p| p.name.to_lowercase())
            .unwrap_or_default();
        let handles = slack_name.trim_start_matches("mpdm-");
        let handles = handles.rsplit_once('-').map_or(handles, |(rest, _)| rest);
        handles
            .split("--")
            .filter(|h| !h.is_empty() && h.to_lowercase() != my_handle)
            .collect::<Vec<_>>()
            .join(", ")
    };
    if !name.is_empty() {
        let _ = sl
            .store
            .describe_chat(chat, true, Some(&name), None, None, None);
    }
}

/// The listed-elsewhere chats: Threads, Activity and Scheduled, pinned first. Scheduled is
/// listed only while something is scheduled (its time is the soonest's, else 0).
pub fn listed_elsewhere(sl: &Sl) -> Result<()> {
    let chats = [
        (THREADS, "Threads", "threads", THREADS_PINNED),
        (ACTIVITY, "Activity", "activity", ACTIVITY_PINNED),
        (SCHEDULED, "Scheduled", "scheduled", SCHEDULED_PINNED),
    ];
    for (id, name, kind, pinned) in chats {
        sl.store
            .describe_chat(id, true, Some(name), None, Some(0), Some(false))?;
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

/// Threads' count: followed replies not read; "@" when one names you.
pub async fn threads_changed(sl: &Sl) {
    let (unread, mentioned) = sl.store.unread_replies();
    let done = if unread == 0 {
        sl.store.set_read(THREADS)
    } else {
        sl.store
            .describe_chat(THREADS, true, None, Some(unread), None, None)
            .and_then(|()| sl.store.set_mention(THREADS, mentioned))
    };
    if let Err(e) = done {
        warn!("counting Threads: {e}");
    }
    sl.chat_changed(THREADS).await;
}

/// The account's own: who you are, your groups, your notification settings.
fn take_self(sl: &Sl, boot: &Value) {
    if let Some((id, person)) = boot.get("self").and_then(|me| people::person_of(me, 0)) {
        let _ = sl.store.set_person(&id, Some(&person.name), None);
    }
    if let Some(groups) = boot.pointer("/subteams/self").and_then(Value::as_array) {
        *sl.my_groups.lock().unwrap() = groups
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }
    if let Some(prefs) = boot.get("prefs") {
        let text = |key: &str| {
            prefs
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let (all, muted) = (text("all_notifications_prefs"), text("muted_channels"));
        *sl.prefs.lock().unwrap() = Prefs::parse(&all, &muted);
        *sl.prefs_text.lock().unwrap() = (all, muted);
    }
}

/// Each chat's mute, and whether it counts every message (set to notify for everything).
pub fn apply_prefs(sl: &Sl) {
    let prefs = sl.prefs.lock().unwrap().clone();
    for chat in sl.store.chat_ids().unwrap_or_default() {
        let kind = sl.store.kind(&chat);
        if !KINDS.contains(&kind.as_str()) {
            continue;
        }
        let muted = prefs.muted(&chat);
        let loud =
            kind != "dm" && !muted && prefs.level(&chat, &kind) == super::notes::Level::Everything;
        let _ = sl.store.describe_chat(
            &chat,
            kind != "dm",
            None,
            None,
            Some(if muted { -1 } else { 0 }),
            None,
        );
        let _ = sl.store.set_loud(&chat, loud);
    }
}

/// The chats of the workspace, from userBoot or users.conversations. Archived and left ones
/// are dropped as they're seen (and as Slack says so live); one they don't list stays,
/// since a workspace's list may hold only some.
fn take_chats(sl: &Sl, conversations: &[Value], open: &HashSet<String>) {
    for conversation in conversations {
        let is_open = conversation.get("is_open").and_then(Value::as_bool);
        let id = conversation
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let is_im = conversation.get("is_im").and_then(Value::as_bool) == Some(true);
        if is_im && is_open == Some(false) && !open.contains(id) {
            continue;
        }
        describe(sl, conversation);
    }
}

/// The first look, once connected: everything the list needs.
pub async fn boot(sl: &Arc<Sl>) -> Result<()> {
    let api = sl.api()?;
    listed_elsewhere(sl)?;
    super::orgs::load(sl);
    let booted = api
        .call(
            "client.userBoot",
            &[
                ("_x_reason", "initial-data"),
                ("version_all_channels", "false"),
                ("omit_channels", "false"),
                ("include_min_version_bump_check", "0"),
            ],
        )
        .await;
    let mut own_dnd = None;
    match booted {
        Ok(boot) => {
            take_self(sl, &boot);
            own_dnd = boot.get("dnd").filter(|dnd| dnd.is_object()).cloned();
            if let Some((id, person)) = boot
                .get("self")
                .and_then(|me| people::person_of(me, super::now()))
            {
                people::learn(sl, &id, person).await;
            }
            let open: HashSet<String> = boot
                .get("is_open")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            let mut conversations: Vec<Value> = boot
                .get("channels")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            conversations.extend(
                boot.get("ims")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
            );
            take_chats(sl, &conversations, &open);
        }
        Err(e) if e.is::<Unavailable>() => {
            plain_boot(sl).await?;
        }
        Err(e) => return Err(e),
    }
    apply_prefs(sl);
    let mut wanted: Vec<String> = vec![sl.me_id()];
    wanted.extend(sl.dm_people.lock().unwrap().values().cloned());
    wanted.extend(
        sl.group_dms
            .lock()
            .unwrap()
            .values()
            .flat_map(|(members, _)| members.clone()),
    );
    let unread = match counts(sl).await {
        Ok(counted) => counted,
        Err(e) => {
            warn!("unread counts: {e:#}");
            Vec::new()
        }
    };
    if let Err(e) = sections(sl).await {
        info!("sidebar sections: {e:#}");
    }
    if let Err(e) = emoji(sl).await {
        warn!("the workspace's emoji: {e:#}");
    }
    if let Err(e) = replies::followed(sl).await {
        info!("followed replies: {e:#}");
    }
    if let Err(e) = super::scheduled::refresh(sl).await {
        info!("scheduled messages: {e:#}");
    }
    super::pins::load_saved(sl).await;
    people::want(sl, wanted).await;
    super::me::load(sl, own_dnd.as_ref()).await;
    forget_old_activity(sl);
    let known = |id: &str| sl.store.chat(id).ok().flatten().is_some();
    for count in unread
        .iter()
        .filter(|c| c.has_unreads && known(&c.id))
        .take(WARM_CHATS)
    {
        match history(sl, &count.id, None, None, WARM_PAGE).await {
            Ok(_) => {
                sl.warm.lock().unwrap().insert(count.id.clone());
            }
            Err(e) => warn!("{}'s newest messages: {e:#}", count.id),
        }
    }
    Ok(())
}

/// The chats, prefs and self from Slack's public methods, when userBoot isn't open.
async fn plain_boot(sl: &Arc<Sl>) -> Result<()> {
    let api = sl.api()?;
    if let Ok(prefs) = api.call("users.prefs.get", &[]).await
        && let Some(prefs) = prefs.get("prefs")
    {
        take_self(sl, &json!({"prefs": prefs}));
    }
    let mut conversations = Vec::new();
    let mut cursor = String::new();
    for _ in 0..CONVERSATION_PAGES {
        let mut form = vec![
            ("types", "public_channel,private_channel,mpim,im"),
            ("exclude_archived", "true"),
            ("limit", "200"),
        ];
        if !cursor.is_empty() {
            form.push(("cursor", &cursor));
        }
        let page = api.call("users.conversations", &form).await?;
        conversations.extend(
            page.get("channels")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        cursor = page
            .pointer("/response_metadata/next_cursor")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if cursor.is_empty() {
            break;
        }
    }
    take_chats(sl, &conversations, &HashSet::new());
    Ok(())
}

/// One chat's place as `client.counts` tells it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Count {
    pub id: String,
    pub last_read: String,
    pub latest: String,
    pub mention_count: u32,
    pub has_unreads: bool,
}

/// How much of each chat is unread, into the store (the newest moved first). Each chat's
/// marks are kept for MarkRead and catching up.
pub async fn counts(sl: &Sl) -> Result<Vec<Count>> {
    let api = sl.api()?;
    let answer = api
        .call(
            "client.counts",
            &[
                ("thread_counts_by_channel", "true"),
                ("org_wide_aware", "true"),
                ("include_file_channels", "true"),
            ],
        )
        .await?;
    let mut found: Vec<Count> = ["channels", "mpims", "ims"]
        .iter()
        .flat_map(|key| {
            answer
                .get(*key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|c| serde_json::from_value(c).ok())
        .collect();
    found.sort_by_key(|count| std::cmp::Reverse(ts_key(&count.latest)));
    for count in &found {
        apply_count(sl, count);
    }
    Ok(found)
}

pub fn apply_count(sl: &Sl, count: &Count) {
    sl.marks.lock().unwrap().insert(
        count.id.clone(),
        (count.last_read.clone(), count.latest.clone()),
    );
    let Ok(Some(chat)) = sl.store.chat(&count.id) else {
        return;
    };
    bump(sl, &chat, seconds(&count.latest));
    let kind = sl.store.kind(&count.id);
    let done = if count.has_unreads {
        let unread = count.mention_count.max(1);
        sl.store
            .describe_chat(&count.id, kind != "dm", None, Some(unread), None, None)
            .and_then(|()| {
                let named =
                    count.mention_count > 0 && matches!(kind.as_str(), "channel" | "private");
                sl.store.set_mention(
                    &count.id,
                    named && !sl.prefs.lock().unwrap().muted(&count.id),
                )
            })
    } else {
        sl.store.set_read(&count.id)
    };
    if let Err(e) = done {
        warn!("{}: {e}", count.id);
    }
}

/// A chat's messages into the store: the page before `before` (Slack's time), or the
/// newest; or, with `after`, those since then (a few pages, so no gap is left where it
/// can be helped). How many came.
pub async fn history(
    sl: &Arc<Sl>,
    chat: &str,
    before: Option<&str>,
    after: Option<&str>,
    limit: u32,
) -> Result<usize> {
    let api = sl.api()?;
    let limit = limit.to_string();
    let mut messages = Vec::new();
    let mut cursor = String::new();
    for _ in 0..if after.is_some() { AFTER_PAGES } else { 1 } {
        let mut form = vec![
            ("channel", chat),
            ("limit", limit.as_str()),
            ("inclusive", "false"),
        ];
        if let Some(before) = before {
            form.push(("latest", before));
        }
        if let Some(after) = after {
            form.push(("oldest", after));
        }
        if !cursor.is_empty() {
            form.push(("cursor", &cursor));
        }
        let page = api.call("conversations.history", &form).await?;
        messages.extend(
            page.get("messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        cursor = page
            .pointer("/response_metadata/next_cursor")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if cursor.is_empty() || page.get("has_more").and_then(Value::as_bool) != Some(true) {
            break;
        }
    }
    let mut wanted = Vec::new();
    for message in &messages {
        match keep(sl, chat, message, false) {
            Ok(Some((incoming, _))) => {
                wanted.push(incoming.sender.clone());
                wanted.extend(incoming.summary.map(|s| s.repliers).unwrap_or_default());
            }
            Ok(None) => {}
            Err(e) => warn!("keeping a message of {chat}: {e:#}"),
        }
        super::emoji_wanted(sl, message);
    }
    let sl = sl.clone();
    tokio::spawn(async move {
        people::want(
            &sl,
            wanted
                .into_iter()
                .filter(|id| id.starts_with(['U', 'W']))
                .collect(),
        )
        .await
    });
    Ok(messages.len())
}

/// After a reconnect that wasn't quick: what moved meanwhile.
pub async fn catch_up(sl: &Arc<Sl>) -> Result<()> {
    let counted = counts(sl).await?;
    let mut moved: Vec<&Count> = counted
        .iter()
        .filter(|count| match sl.store.newest(&count.id) {
            Some((newest, _)) => later(&count.latest, &newest),
            None => false,
        })
        .collect();
    moved.truncate(CATCH_UP_CHATS);
    for count in moved {
        let newest = sl.store.newest(&count.id).map(|(id, _)| id);
        if let Err(e) = history(sl, &count.id, None, newest.as_deref(), 50).await {
            warn!("catching up {}: {e:#}", count.id);
        }
        apply_count(sl, count);
    }
    // (chats not caught up are fetched when opened: their newest isn't held)
    for count in counted.iter().skip(CATCH_UP_CHATS) {
        sl.warm.lock().unwrap().remove(&count.id);
    }
    if let Err(e) = replies::followed(sl).await {
        info!("followed replies: {e:#}");
    }
    if let Err(e) = super::scheduled::refresh(sl).await {
        info!("scheduled messages: {e:#}");
    }
    super::me::load(sl, None).await;
    if let Some(bus) = sl.bus.get() {
        bus.history("").await;
    }
    Ok(())
}

/// A sidebar section: a folder of chats.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Section {
    pub id: String,
    pub name: String,
    /// Slack's type: "standard" (yours), "channels", "direct_messages", "stars", ...
    pub kind: String,
    pub chats: Vec<String>,
}

/// The sections in Slack's order, which is a list linked by `next_channel_section_id`.
pub fn sections_of(answer: &Value) -> Vec<Section> {
    let listed = answer
        .get("channel_sections")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut by_id: HashMap<String, (Section, String)> = HashMap::new();
    let mut order = Vec::new();
    for s in &listed {
        let text = |key: &str| {
            s.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let id = text("channel_section_id");
        let kind = text("type");
        let name = match text("name") {
            name if !name.is_empty() => name,
            _ => match kind.as_str() {
                "channels" => "Channels",
                "direct_messages" => "Direct messages",
                "stars" => "Starred",
                "recent_apps" => "Apps",
                "slack_connect" => "External connections",
                _ => "Section",
            }
            .to_string(),
        };
        let chats = s
            .pointer("/channel_ids_page/channel_ids")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        order.push(id.clone());
        by_id.insert(
            id.clone(),
            (
                Section {
                    id,
                    name,
                    kind,
                    chats,
                },
                text("next_channel_section_id"),
            ),
        );
    }
    let pointed: HashSet<&String> = by_id.values().map(|(_, next)| next).collect();
    let mut at = order.iter().find(|id| !pointed.contains(id)).cloned();
    let mut sorted = Vec::new();
    let mut taken = HashSet::new();
    while let Some(id) = at.take() {
        if !taken.insert(id.clone()) {
            break;
        }
        if let Some((section, next)) = by_id.get(&id) {
            sorted.push(section.clone());
            at = (!next.is_empty()).then(|| next.clone());
        }
    }
    for id in order {
        if !taken.contains(&id)
            && let Some((section, _)) = by_id.get(&id)
        {
            sorted.push(section.clone());
        }
    }
    sorted
}

async fn sections(sl: &Sl) -> Result<()> {
    let answer = sl.api()?.call("users.channelSections.list", &[]).await?;
    let found = sections_of(&answer);
    sl.store
        .set_meta("sections", &serde_json::to_string(&found)?)?;
    *sl.sections.lock().unwrap() = found;
    Ok(())
}

/// The sections as folders, in Slack's order (Starred first when it holds any), each with
/// its chats; "Channels" and "Direct messages" when Slack gave none.
pub fn folders(sl: &Sl) -> Vec<(Section, Vec<String>)> {
    let mut sections = sl.sections.lock().unwrap().clone();
    if sections.is_empty() {
        sections = sl
            .store
            .meta("sections")
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
    }
    if sections.is_empty() {
        sections = vec![
            Section {
                id: "channels".into(),
                name: "Channels".into(),
                kind: "channels".into(),
                chats: Vec::new(),
            },
            Section {
                id: "dms".into(),
                name: "Direct messages".into(),
                kind: "direct_messages".into(),
                chats: Vec::new(),
            },
        ];
    }
    if let Some(at) = sections
        .iter()
        .position(|s| s.kind == "stars" && !s.chats.is_empty())
    {
        let stars = sections.remove(at);
        sections.insert(0, stars);
    }
    let named: HashSet<String> = sections.iter().flat_map(|s| s.chats.clone()).collect();
    let every: Vec<(String, String)> = sl
        .store
        .chat_ids()
        .unwrap_or_default()
        .into_iter()
        .map(|id| {
            let kind = sl.store.kind(&id);
            (id, kind)
        })
        .collect();
    sections
        .into_iter()
        .filter(|s| !(s.kind == "stars" && s.chats.is_empty()))
        .map(|section| {
            let chats = match section.kind.as_str() {
                "channels" => every
                    .iter()
                    .filter(|(id, kind)| {
                        matches!(kind.as_str(), "channel" | "private") && !named.contains(id)
                    })
                    .map(|(id, _)| id.clone())
                    .collect(),
                "direct_messages" => every
                    .iter()
                    .filter(|(id, kind)| {
                        matches!(kind.as_str(), "dm" | "group-dm") && !named.contains(id)
                    })
                    .map(|(id, _)| id.clone())
                    .collect(),
                _ => section.chats.clone(),
            };
            (section, chats)
        })
        .collect()
}

/// The workspace's own emoji (`emoji.list`), aliases followed.
pub async fn emoji(sl: &Sl) -> Result<()> {
    let answer = sl.api()?.call("emoji.list", &[]).await?;
    if let Some(listed) = answer.get("emoji").and_then(Value::as_object) {
        *sl.custom.lock().unwrap() = super::emoji::resolve(listed);
    }
    Ok(())
}

/// Activity is kept 30 days.
fn forget_old_activity(sl: &Sl) {
    let month_ago = super::now() - 30 * 86400;
    if let Err(e) = sl.store.forget_before(ACTIVITY, month_ago) {
        warn!("forgetting old activity: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoNames;
    impl text::Names for NoNames {
        fn person(&self, id: &str) -> Option<String> {
            (id == "U1").then(|| "Alice".into())
        }
        fn channel(&self, _: &str) -> Option<String> {
            None
        }
        fn custom(&self, _: &str) -> bool {
            false
        }
    }

    #[test]
    fn slack_times() {
        assert_eq!(seconds("1700000000.000100"), 1_700_000_000);
        assert!(later("1700000000.000200", "1700000000.000100"));
        assert!(later("1700000001.0", "1700000000.999999"));
        assert!(!later("1700000000.000100", "1700000000.000100"));
        assert!(later("1700000000.1", "1700000000.000200"));
        assert_eq!(just_before("1700000000.000100"), "1700000000.000099");
        assert_eq!(just_before("1700000000.000000"), "1699999999.999999");
    }

    #[test]
    fn messages_as_the_store_keeps_them() {
        let parent = json!({"type": "message", "user": "U1", "text": "lunch <@U_ME>?", "ts": "1700000000.000100",
            "thread_ts": "1700000000.000100", "reply_count": 3, "reply_users": ["U2", "U3"], "latest_reply": "1700000300.000100",
            "subscribed": true, "last_read": "1700000200.000100", "client_msg_id": "x", "team": "T1",
            "blocks": [{"type": "rich_text", "elements": [{"type": "rich_text_section", "elements": [
                {"type": "text", "text": "lunch "}, {"type": "user", "user_id": "U_ME"}, {"type": "text", "text": "?"}]}]}]});
        let read = read(&parent, "U_ME", &NoNames).unwrap();
        assert_eq!(
            (
                read.id.as_str(),
                read.ts,
                read.sender.as_str(),
                read.from_me
            ),
            ("1700000000.000100", 1_700_000_000, "U1", false)
        );
        assert_eq!(
            (read.kind, read.text.as_str(), read.parent.as_str()),
            ("text", "lunch @U_ME?", "")
        );
        let summary = read.summary.unwrap();
        assert_eq!(
            (summary.count, summary.repliers.clone(), summary.following),
            (3, vec!["U3".to_string(), "U2".to_string()], Some(true))
        );
        let kept: Value = serde_json::from_slice(&read.raw).unwrap();
        assert!(kept.get("client_msg_id").is_none() && kept.get("blocks").is_some());

        let reply = json!({"type": "message", "subtype": "thread_broadcast", "user": "U_ME", "text": "sure", "ts": "1700000300.000100", "thread_ts": "1700000000.000100"});
        let reply = super::read(&reply, "U_ME", &NoNames).unwrap();
        assert_eq!(
            (
                reply.parent.as_str(),
                reply.in_chat,
                reply.from_me,
                reply.summary.is_none()
            ),
            ("1700000000.000100", true, true, true)
        );

        let bot = json!({"type": "message", "subtype": "bot_message", "bot_id": "B1", "username": "Deploys", "text": "", "ts": "5.0",
            "attachments": [{"fallback": "Deployed *main*", "color": "good", "fields": [1, 2]}]});
        let bot = super::read(&bot, "U_ME", &NoNames).unwrap();
        assert_eq!(
            (
                bot.sender.as_str(),
                bot.sender_name.as_str(),
                bot.text.as_str()
            ),
            ("B1", "Deploys", "Deployed *main*")
        );
        let kept: Value = serde_json::from_slice(&bot.raw).unwrap();
        assert!(kept["attachments"][0].get("fields").is_none());

        let joined = json!({"type": "message", "subtype": "channel_join", "user": "U1", "text": "<@U1> has joined the channel", "ts": "6.0"});
        let joined = super::read(&joined, "U_ME", &NoNames).unwrap();
        assert_eq!(
            (joined.kind, joined.text.as_str()),
            ("notice", "@Alice has joined the channel")
        );

        let photo = json!({"type": "message", "user": "U1", "text": "", "ts": "7.0", "files": [
            {"id": "F1", "name": "IMG_1.jpg", "title": "IMG_1.jpg", "mimetype": "image/jpeg", "size": 1000, "url_private": "https://files.slack.com/x",
             "thumb_64": "drop me", "original_w": 800, "original_h": 600}]});
        let photo = super::read(&photo, "U_ME", &NoNames).unwrap();
        assert_eq!((photo.kind, photo.text.as_str()), ("image", "IMG_1.jpg"));
        let kept: Value = serde_json::from_slice(&photo.raw).unwrap();
        assert!(
            kept["files"][0].get("thumb_64").is_none()
                && kept["files"][0].get("original_w").is_some()
        );

        let clip = json!({"type": "message", "user": "U1", "text": "", "ts": "8.0", "files": [{"id": "F2", "subtype": "slack_audio", "mimetype": "audio/webm"}]});
        assert_eq!(super::read(&clip, "U_ME", &NoNames).unwrap().kind, "voice");
        let gone = json!({"type": "message", "subtype": "tombstone", "text": "This message was deleted.", "ts": "9.0", "reply_count": 2});
        assert_eq!(
            super::read(&gone, "U_ME", &NoNames).unwrap().kind,
            "deleted"
        );
        // the socket's notes about a message aren't one
        assert!(
            super::read(
                &json!({"type": "message", "subtype": "message_changed", "ts": "1.0"}),
                "U_ME",
                &NoNames
            )
            .is_none()
        );
        assert!(
            super::read(
                &json!({"type": "message", "text": "no ts"}),
                "U_ME",
                &NoNames
            )
            .is_none()
        );
    }

    #[test]
    fn sections_in_slacks_order() {
        let answer = json!({"channel_sections": [
            {"channel_section_id": "S3", "name": "", "type": "direct_messages", "next_channel_section_id": "", "channel_ids_page": {"channel_ids": []}},
            {"channel_section_id": "S1", "name": "Team", "type": "standard", "next_channel_section_id": "S2", "channel_ids_page": {"channel_ids": ["C1", "C2"]}},
            {"channel_section_id": "S0", "name": "", "type": "stars", "next_channel_section_id": "S1", "channel_ids_page": {"channel_ids": ["D1"]}},
            {"channel_section_id": "S2", "name": "", "type": "channels", "next_channel_section_id": "S3"},
            {"channel_section_id": "S9", "name": "Loose", "type": "standard", "next_channel_section_id": "S9"}
        ]});
        let sections = sections_of(&answer);
        let names: Vec<&str> = sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(
            names,
            ["Starred", "Team", "Channels", "Direct messages", "Loose"]
        );
        assert_eq!(sections[1].chats, ["C1", "C2"]);
    }
}
