use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use grammers_client::Client;
use grammers_client::media::Document;
use grammers_client::message::Message;
use grammers_client::peer::{Dialog, Peer, User};
use grammers_session::Session;
use grammers_session::types::{PeerId, PeerInfo, PeerKind, PeerRef};
use grammers_tl_types::{self as tl, Deserializable, Serializable};
use log::{info, warn};

use super::Tg;
use super::summary::summary;
use crate::store::{self, ChatFacts, preview};

pub(super) const ARCHIVE_FOLDER: i32 = 1;
const FOREVER_MUTE: i32 = i32::MAX - 1;

pub(super) fn chat_id(peer: PeerId) -> String {
    peer.bot_api_dialog_id()
        .map_or_else(String::new, |id| id.to_string())
}

pub(super) fn peer_id(chat: &str) -> Option<PeerId> {
    PeerId::from_bot_api_dialog_id(chat.parse().ok()?)
}

pub(super) async fn peer_ref(tg: &Tg, chat: &str) -> Result<PeerRef> {
    let peer = peer_id(chat).ok_or_else(|| anyhow!("not a Telegram chat: {chat}"))?;
    tg.session
        .peer_ref(peer)
        .await
        .map_err(|e| anyhow!("{e}"))?
        .ok_or_else(|| anyhow!("unknown chat {chat}"))
}

pub(super) fn is_group_chat(chat: &str) -> bool {
    peer_id(chat).is_some_and(is_group)
}

pub(super) fn message_id(id: &str) -> Result<i32> {
    id.parse()
        .map_err(|_| anyhow!("not a Telegram message id: {id}"))
}

pub(super) fn is_group(peer: PeerId) -> bool {
    !matches!(peer.kind(), PeerKind::User)
}

fn is_stranger(user: &User) -> bool {
    !user.is_self() && (user.is_bot() || !user.contact())
}

pub(super) fn remember(tg: &Tg, peer: &Peer) {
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
            tg.store.set_stranger(&id, is_stranger(user)).ok();
            tg.store.set_person(&id, Some(name.trim()), user.username())
        }
        _ => tg
            .store
            .describe_chat(&id, true, ChatFacts::named(peer.name())),
    };
    if let Err(e) = done {
        warn!("keeping {id}'s name: {e}");
    }
}

pub(super) fn mine(tg: &Tg, message: &Message) -> bool {
    message.outgoing() || chat_id(message.peer_id()) == tg.me()
}

pub(super) fn document_attributes(document: &Document) -> Vec<tl::enums::DocumentAttribute> {
    match &document.raw.document {
        Some(tl::enums::Document::Document(d)) => d.attributes.clone(),
        _ => Vec::new(),
    }
}

fn story_reply(tg: &Tg, story: tl::types::MessageReplyStoryHeader) -> (String, String) {
    (
        String::new(),
        super::stories::quoted(tg, PeerId::from(story.peer), story.story_id),
    )
}

fn quoted(tg: &Tg, chat: &str, message: &Message) -> (String, String) {
    if let Some(tl::enums::MessageReplyHeader::MessageReplyStoryHeader(story)) =
        message.reply_header()
    {
        return story_reply(tg, story);
    }
    let Some(tl::enums::MessageReplyHeader::Header(header)) = message.reply_header() else {
        return Default::default();
    };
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

pub(super) fn keep(tg: &Tg, message: &Message, live: bool) -> Result<bool> {
    let chat = chat_id(message.peer_id());
    if let Some(peer) = message.peer() {
        remember(tg, peer);
    }
    let (kind, text) = summary(message);
    let (sender, sender_name) = sender(tg, message);
    let id = message.id().to_string();
    let ours = mine(tg, message);
    let status = if ours && (message.id() <= tg.read_outbox(&chat) || chat == tg.me()) {
        store::status::READ
    } else {
        store::status::SENT
    };
    let raw = message.raw.to_bytes();
    let reply = quoted(tg, &chat, message);
    let added = tg.store.add_message(
        store::Message {
            chat: &chat,
            id: &id,
            sender: &sender,
            sender_name: &sender_name,
            from_me: ours,
            ts: message.date().as_second(),
            kind,
            text: &text,
            quoted: &reply.1,
            quoted_id: &reply.0,
            status,
            raw: Some(&raw),
        },
        is_group(message.peer_id()),
        live,
    )?;
    if !added {
        tg.store.set_raw(&chat, &id, &raw)?;
    }
    super::incoming::all_reactions_of(tg, &chat, &message.raw);
    Ok(added)
}

pub(super) fn decode(raw: &[u8]) -> Option<tl::enums::Message> {
    tl::enums::Message::from_bytes(raw).ok()
}

pub(super) fn album_of(raw: &tl::enums::Message) -> String {
    match raw {
        tl::enums::Message::Message(m) => m.grouped_id.map(|id| id.to_string()).unwrap_or_default(),
        _ => String::new(),
    }
}

pub(super) fn muted_until(settings: &tl::enums::PeerNotifySettings) -> i64 {
    let tl::enums::PeerNotifySettings::Settings(settings) = settings;
    match settings.mute_until {
        Some(until) if until >= FOREVER_MUTE => -1,
        Some(until) if until > 0 => i64::from(until) * 1000,
        _ => 0,
    }
}

fn unread_count(dialog: &Dialog, unread: i32) -> u32 {
    let unread = u32::try_from(unread).unwrap_or(0);
    let only_a_notice = unread == 1
        && dialog
            .last_message
            .as_ref()
            .is_some_and(|m| summary(m).0 == "notice");
    if only_a_notice { 0 } else { unread }
}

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
    let archived = raw.folder_id == Some(ARCHIVE_FOLDER);
    tg.store.describe_chat(
        &chat,
        group,
        ChatFacts {
            unread: Some(unread_count(dialog, raw.unread_count)),
            muted_until: Some(muted_until(&raw.notify_settings)),
            archived: Some(archived),
            ..ChatFacts::default()
        },
    )?;
    if let Peer::User(user) = dialog.peer() {
        tg.store.set_stranger(&chat, is_stranger(user))?;
    }
    let (kind, readonly) = kind_of(dialog.peer());
    tg.store.set_kind(&chat, kind, readonly)?;
    let pinned = if raw.pinned {
        i64::from(raw.top_message.max(1))
    } else {
        0
    };
    tg.store.set_pinned(&chat, group, pinned)?;
    tg.store.set_marked(&chat, group, raw.unread_mark)?;
    if raw.unread_mentions_count > 0 {
        tg.store.set_mentioned(&chat)?;
    } else {
        tg.store.set_mention(&chat, false)?;
    }
    Ok(())
}

pub(super) fn kind_of(peer: &Peer) -> (&'static str, bool) {
    match peer {
        Peer::User(user) => (if user.is_bot() { "bot" } else { "" }, false),
        Peer::Group(group) => match &group.raw {
            tl::enums::Chat::Chat(_) => ("group", false),
            tl::enums::Chat::Channel(c) => kind_of_channel(c),
            _ => ("group", true),
        },
        Peer::Channel(channel) => kind_of_channel(&channel.raw),
        Peer::Community(_) => ("", false),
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

pub(super) async fn dialogs(tg: &Tg, client: &Client) -> Result<Vec<(String, Peer)>> {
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

pub(super) async fn page(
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

pub(super) fn picture_path(pictures: &Path, chat: &str) -> PathBuf {
    pictures.join(format!("{chat}.jpg"))
}

pub(super) async fn remember_peers(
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
