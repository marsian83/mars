//! Telegram's chats and messages into the store: ids, names, what a message says, the
//! chat list (unread, muted, archived, pinned), and history, which Telegram keeps whole on
//! its servers: we hold each chat's latest page and fetch older pages as they are read.
//!
//! Ids: a chat is its Bot API id as text ("12345" a person, "-12345" a small group,
//! "-100…" a channel or supergroup); a message is its number within the chat.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Result, anyhow};
use grammers_client::Client;
use grammers_client::media::Media;
use grammers_client::message::Message;
use grammers_client::peer::{Dialog, Peer, User};
use grammers_session::Session;
use grammers_session::types::{PeerId, PeerInfo, PeerRef};
use grammers_tl_types::{self as tl, Deserializable, Serializable};
use log::{info, warn};

use super::Tg;
use crate::store::{self, preview};

pub fn chat_id(peer: PeerId) -> String {
    peer.bot_api_dialog_id()
        .map_or_else(String::new, |id| id.to_string())
}

pub fn peer_id(chat: &str) -> Option<PeerId> {
    PeerId::from_bot_api_dialog_id(chat.parse().ok()?)
}

/// What a chat is addressed by (its id and access hash, kept in the session).
pub async fn peer_ref(tg: &Tg, chat: &str) -> Result<PeerRef> {
    let peer = peer_id(chat).ok_or_else(|| anyhow!("not a Telegram chat: {chat}"))?;
    use grammers_session::Session;
    tg.session
        .peer_ref(peer)
        .await
        .map_err(|e| anyhow!("{e}"))?
        .ok_or_else(|| anyhow!("unknown chat {chat}"))
}

pub fn message_id(id: &str) -> Result<i32> {
    id.parse()
        .map_err(|_| anyhow!("not a Telegram message id: {id}"))
}

/// Shown with sender names: groups, supergroups, and channels (a channel's posts are its own).
pub fn is_group(peer: PeerId) -> bool {
    !matches!(peer.kind(), grammers_session::types::PeerKind::User)
}

/// A person's or a group's name, as Telegram gives it: for a contact, the name you saved.
pub fn remember(tg: &Tg, peer: &Peer) {
    let id = chat_id(peer.id());
    if id.is_empty() {
        return;
    }
    let done = match peer {
        Peer::User(user) => {
            let name = if user.is_self() {
                "Saved Messages".to_string()
            } else {
                user.full_name()
            };
            let name = if user.deleted() && name.trim().is_empty() {
                "Deleted Account".to_string()
            } else {
                name
            };
            // (their chat, where there is one: someone you haven't saved, or a bot, never counts)
            let _ = tg
                .store
                .set_stranger(&id, !user.is_self() && (user.is_bot() || !user.contact()));
            tg.store.set_person(&id, Some(name.trim()), user.username())
        }
        _ => tg
            .store
            .describe_chat(&id, true, peer.name(), None, None, None),
    };
    if let Err(e) = done {
        warn!("keeping {id}'s name: {e}");
    }
}

fn duration(seconds: Option<f64>) -> String {
    let s = seconds.unwrap_or(0.0).round() as u64;
    if s == 0 {
        String::new()
    } else {
        format!(" ({}:{:02})", s / 60, s % 60)
    }
}

/// Ours: sent by this account from any device. (Telegram leaves the "outgoing" flag off
/// in Saved Messages, where everything is ours.)
pub fn mine(tg: &Tg, message: &Message) -> bool {
    message.outgoing() || chat_id(message.peer_id()) == tg.me()
}

/// What kind of message it is, and its line: the text, or what stands for its media.
pub fn summary(message: &Message) -> (&'static str, String) {
    if let Some(action) = message.action() {
        return action_line(message, action, message.outgoing());
    }
    let text = super::format::text_of(message);
    let with = |what: &str| store::labelled(what, &text);
    let Some(media) = message.media() else {
        return ("text", text);
    };
    match media {
        Media::Photo(_) => ("image", with("Photo")),
        Media::Sticker(sticker) => (
            "sticker",
            format!("{} Sticker", sticker.emoji()).trim().to_string(),
        ),
        Media::Document(document) => {
            let attributes = document_attributes(&document);
            if let Some(audio) = attributes.iter().find_map(|a| match a {
                tl::enums::DocumentAttribute::Audio(audio) => Some(audio),
                _ => None,
            }) {
                if audio.voice {
                    return (
                        "voice",
                        with(&format!(
                            "Voice message{}",
                            duration(Some(f64::from(audio.duration)))
                        )),
                    );
                }
                let title = match (audio.performer.as_deref(), audio.title.as_deref()) {
                    (Some(who), Some(title)) => format!("{who} – {title}"),
                    (None, Some(title)) => title.to_string(),
                    _ => document.name().unwrap_or("Audio").to_string(),
                };
                return ("audio", with(&title));
            }
            let video = attributes.iter().find_map(|a| match a {
                tl::enums::DocumentAttribute::Video(video) => Some(video),
                _ => None,
            });
            let animated = attributes
                .iter()
                .any(|a| matches!(a, tl::enums::DocumentAttribute::Animated));
            match video {
                Some(_) if animated => ("video", with("GIF")),
                Some(video) if video.round_message => (
                    "video",
                    with(&format!("Video message{}", duration(Some(video.duration)))),
                ),
                Some(video) => (
                    "video",
                    with(&format!("Video{}", duration(Some(video.duration)))),
                ),
                None => (
                    "document",
                    with(document.name().filter(|n| !n.is_empty()).unwrap_or("File")),
                ),
            }
        }
        Media::Contact(contact) => {
            let name = format!("{} {}", contact.first_name(), contact.last_name());
            ("contact", with(name.trim()))
        }
        Media::Poll(poll) => {
            let question = match poll.question() {
                tl::enums::TextWithEntities::Entities(q) => q.text.clone(),
            };
            ("poll", format!("Poll: {question}"))
        }
        Media::Geo(_) | Media::GeoLive(_) => ("location", with("Location")),
        Media::Venue(venue) => ("location", with(venue.title())),
        Media::Dice(dice) => ("text", dice.emoji().to_string()),
        Media::WebPage(_) => ("text", text),
        _ => ("text", with("Message")),
    }
}

pub fn document_attributes(
    document: &grammers_client::media::Document,
) -> Vec<tl::enums::DocumentAttribute> {
    match &document.raw.document {
        Some(tl::enums::Document::Document(d)) => d.attributes.clone(),
        _ => Vec::new(),
    }
}

/// A line about the chat ("Alice joined"), for the service messages people see.
fn action_line(
    message: &Message,
    action: &tl::enums::MessageAction,
    ours: bool,
) -> (&'static str, String) {
    use tl::enums::MessageAction as A;
    let who = if ours {
        "You".to_string()
    } else {
        message
            .sender()
            .and_then(|s| s.name().map(str::to_string))
            .unwrap_or_else(|| "Someone".to_string())
    };
    let line = match action {
        A::ChatCreate(c) => format!("{who} created the group “{}”", c.title),
        A::ChannelCreate(c) => format!("Channel “{}” created", c.title),
        A::ChatEditTitle(c) => format!("{who} renamed the group to “{}”", c.title),
        A::ChatEditPhoto(_) => format!("{who} changed the group photo"),
        A::ChatDeletePhoto => format!("{who} removed the group photo"),
        A::ChatAddUser(_) => format!("{who} added someone"),
        A::ChatDeleteUser(_) => format!("{who} left"),
        A::ChatJoinedByLink(_) | A::ChatJoinedByRequest => format!("{who} joined"),
        A::PinMessage => format!("{who} pinned a message"),
        A::HistoryClear => "History cleared".to_string(),
        A::ScreenshotTaken => format!("{who} took a screenshot"),
        A::ContactSignUp => format!("{who} joined Telegram"),
        A::SetMessagesTtl(t) if t.period == 0 => format!("{who} turned off auto-delete"),
        A::SetMessagesTtl(_) => format!("{who} turned on auto-delete"),
        A::PhoneCall(call) => {
            let missed = matches!(call.reason, Some(tl::enums::PhoneCallDiscardReason::Missed));
            let kind = if call.video { "Video call" } else { "Call" };
            let line = if missed {
                format!("Missed {}", kind.to_lowercase())
            } else if ours {
                format!("Outgoing {}", kind.to_lowercase())
            } else {
                format!("Incoming {}", kind.to_lowercase())
            };
            return ("call", line + &duration(call.duration.map(f64::from)));
        }
        A::GroupCall(_) => "Voice chat".to_string(),
        _ => "Something changed in the chat".to_string(),
    };
    ("notice", line)
}

/// The message it answers: its id when it is in this chat, and it as one line (the part
/// quoted, else what we hold of it).
fn quoted(tg: &Tg, chat: &str, message: &Message) -> (String, String) {
    if let Some(tl::enums::MessageReplyHeader::MessageReplyStoryHeader(story)) =
        message.reply_header()
    {
        return (
            String::new(),
            super::stories::quoted(tg, PeerId::from(story.peer), story.story_id),
        );
    }
    let Some(tl::enums::MessageReplyHeader::Header(header)) = message.reply_header() else {
        return Default::default();
    };
    // (a forum topic's message that answers nothing points at the topic's first message)
    if header.forum_topic && header.reply_to_top_id.is_none() && header.quote_text.is_none() {
        return Default::default();
    }
    let Some(id) = header
        .reply_to_msg_id
        .filter(|_| header.reply_to_peer_id.is_none())
    else {
        return (
            String::new(),
            header.quote_text.map(|q| preview(&q)).unwrap_or_default(),
        );
    };
    let id = id.to_string();
    let text = match header.quote_text.filter(|q| !q.is_empty()) {
        Some(quote) => preview(&quote),
        None => tg
            .store
            .message(chat, &id)
            .ok()
            .flatten()
            .map(|shown| preview(&shown.text))
            .unwrap_or_default(),
    };
    (id, text)
}

fn sender(tg: &Tg, message: &Message) -> (String, String) {
    if mine(tg, message) {
        return (tg.me(), String::new());
    }
    match message.sender() {
        // (a channel's own post: no one in particular)
        Some(peer) if peer.id() == message.peer_id() && is_group(peer.id()) => {
            (String::new(), String::new())
        }
        Some(peer) => {
            remember(tg, peer);
            (
                chat_id(peer.id()),
                peer.name().unwrap_or_default().to_string(),
            )
        }
        None => match message.sender_id() {
            Some(id) => (chat_id(id), String::new()),
            None => (String::new(), String::new()),
        },
    }
}

/// Keeps a message; `live` ones count as unread (and are new: a notification may follow).
/// True when it wasn't held already.
pub fn keep(tg: &Tg, message: &Message, live: bool) -> Result<bool> {
    let chat = chat_id(message.peer_id());
    if let Some(peer) = message.peer() {
        remember(tg, peer);
    }
    let (kind, text) = summary(message);
    let (sender, sender_name) = sender(tg, message);
    let id = message.id().to_string();
    let ours = mine(tg, message);
    // (Saved Messages: read as it is written)
    let status = if ours && (message.id() <= tg.read_outbox(&chat) || chat == tg.me()) {
        store::status::READ
    } else {
        store::status::SENT
    };
    let raw = message.raw.to_bytes();
    let quoted = quoted(tg, &chat, message);
    let added = tg.store.add_message(
        &store::Message {
            chat: &chat,
            id: &id,
            sender: &sender,
            sender_name: &sender_name,
            from_me: ours,
            ts: message.date().as_second(),
            kind,
            text: &text,
            quoted: &quoted.1,
            quoted_id: &quoted.0,
            status,
            raw: Some(&raw),
        },
        is_group(message.peer_id()),
        live,
    )?;
    // (held already: kept as it is now, its views, counts and buttons)
    if !added {
        tg.store.set_raw(&chat, &id, &raw)?;
    }
    // (history comes with its reactions too, not only what arrives live)
    super::incoming::all_reactions_of(tg, &chat, &message.raw);
    Ok(added)
}

/// A message back from what was kept of it.
pub fn decode(raw: &[u8]) -> Option<tl::enums::Message> {
    tl::enums::Message::from_bytes(raw).ok()
}

/// The album a photo or video was sent in (Telegram's grouped id), or "".
pub fn album_of(raw: &tl::enums::Message) -> String {
    match raw {
        tl::enums::Message::Message(m) => m.grouped_id.map(|id| id.to_string()).unwrap_or_default(),
        _ => String::new(),
    }
}

pub fn muted_until(settings: &tl::enums::PeerNotifySettings) -> i64 {
    let tl::enums::PeerNotifySettings::Settings(settings) = settings;
    match settings.mute_until {
        // Telegram writes "for ever" as a date far ahead (2^31 - 1)
        Some(until) if until >= i32::MAX - 1 => -1,
        Some(until) if until > 0 => i64::from(until) * 1000,
        _ => 0,
    }
}

/// One chat of the list: its name, unread count, settings, last message.
fn describe(tg: &Tg, dialog: &Dialog) -> Result<()> {
    let chat = chat_id(dialog.peer_id());
    remember(tg, dialog.peer());
    let tl::enums::Dialog::Dialog(raw) = &dialog.raw else {
        return Ok(());
    };
    tg.set_read_outbox(&chat, raw.read_outbox_max_id);
    let group = is_group(dialog.peer_id());
    if let Some(message) = &dialog.last_message {
        keep(tg, message, false)?;
    }
    let mut unread = u32::try_from(raw.unread_count).unwrap_or(0);
    // "Alice joined Telegram" alone is nothing to read (live notices never count either)
    if unread == 1
        && dialog
            .last_message
            .as_ref()
            .is_some_and(|m| summary(m).0 == "notice")
    {
        unread = 0;
    }
    let archived = raw.folder_id == Some(1);
    tg.store.describe_chat(
        &chat,
        group,
        None,
        Some(unread),
        Some(muted_until(&raw.notify_settings)),
        Some(archived),
    )?;
    if let Peer::User(user) = dialog.peer() {
        tg.store
            .set_stranger(&chat, !user.is_self() && (user.is_bot() || !user.contact()))?;
    }
    let (kind, readonly) = kind_of(dialog.peer());
    tg.store.set_kind(&chat, kind, readonly)?;
    tg.store.set_pinned(
        &chat,
        group,
        if raw.pinned {
            i64::from(raw.top_message.max(1))
        } else {
            0
        },
    )?;
    tg.store.set_marked(&chat, group, raw.unread_mark)?;
    if raw.unread_mentions_count > 0 {
        tg.store.set_mentioned(&chat)?;
    } else {
        tg.store.set_mention(&chat, false)?;
    }
    Ok(())
}

/// What kind of chat a peer is, and whether you can't write in it (a channel you don't
/// post in; a group that took your right to write away).
pub fn kind_of(peer: &Peer) -> (&'static str, bool) {
    match peer {
        Peer::User(user) => (if user.is_bot() { "bot" } else { "" }, false),
        Peer::Group(group) => match &group.raw {
            tl::enums::Chat::Chat(_) => ("group", false),
            tl::enums::Chat::Channel(c) => kind_of_channel(c),
            _ => ("group", true), // (one you left, or were taken out of)
        },
        Peer::Channel(channel) => kind_of_channel(&channel.raw),
        _ => ("", false),
    }
}

fn kind_of_channel(c: &tl::types::Channel) -> (&'static str, bool) {
    let posts = c.creator
        || c.admin_rights
            .as_ref()
            .is_some_and(|tl::enums::ChatAdminRights::Rights(r)| r.post_messages);
    if c.broadcast {
        ("channel", !posts)
    } else if c.forum {
        ("forum", false)
    } else {
        ("group", false)
    }
}

/// The whole chat list (archived ones too), newest first, with each chat's peer (to
/// fetch its picture by, later).
pub async fn dialogs(tg: &Tg, client: &Client) -> Result<Vec<(String, Peer)>> {
    let mut chats = Vec::new();
    let mut dialogs = client.iter_dialogs();
    while let Some(dialog) = dialogs.next().await? {
        if let Err(e) = describe(tg, &dialog) {
            warn!("chat {}: {e}", chat_id(dialog.peer_id()));
        }
        chats.push((chat_id(dialog.peer_id()), dialog.peer().clone()));
    }
    info!("{} chats", chats.len());
    Ok(chats)
}

/// A page of a chat's history: the newest (`before` 0) or the one before a message.
pub async fn page(
    tg: &Tg,
    client: &Client,
    chat: &str,
    before: i32,
    limit: usize,
) -> Result<usize> {
    let peer = peer_ref(tg, chat).await?;
    let mut messages = client.iter_messages(peer).limit(limit);
    if before > 0 {
        messages = messages.offset_id(before);
    }
    let mut count = 0;
    while let Some(message) = messages.next().await? {
        keep(tg, &message, false)?;
        count += 1;
    }
    Ok(count)
}

/// Where a chat's picture is kept.
pub fn picture_path(pictures: &Path, chat: &str) -> std::path::PathBuf {
    pictures.join(format!("{chat}.jpg"))
}

/// The people and channels a listing names: kept where they can be addressed, and by name.
pub async fn remember_peers(
    tg: &Tg,
    client: &Client,
    users: Vec<tl::enums::User>,
    chats: Vec<tl::enums::Chat>,
) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let mut usable = Vec::new();
    for raw in users {
        let whole =
            matches!(&raw, tl::enums::User::User(user) if !user.min && user.access_hash.is_some());
        let peer = Peer::User(User::from_raw(client, raw));
        if let Peer::User(user) = &peer
            && !user.is_self()
        {
            names.insert(chat_id(peer.id()), user.full_name().trim().to_string());
        }
        if whole {
            remember(tg, &peer);
            usable.push(PeerInfo::from(&peer));
        }
    }
    for raw in chats {
        let whole = matches!(&raw, tl::enums::Chat::Channel(channel) if !channel.min && channel.access_hash.is_some());
        let peer = Peer::from_raw(client, raw);
        names.insert(
            chat_id(peer.id()),
            peer.name().unwrap_or_default().to_string(),
        );
        if whole {
            remember(tg, &peer);
            usable.push(PeerInfo::from(&peer));
        }
    }
    if let Err(e) = tg.session.cache_peers(usable).await {
        warn!("keeping the peers of a listing: {e}");
    }
    names
}
