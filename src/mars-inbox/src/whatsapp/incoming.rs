//! What arrives: messages (and their edits, deletions, reactions), receipts, history, and
//! what the account's other devices changed (mutes, archives, contacts, reads).

use std::sync::Arc;
use std::time::Duration;

use log::{error, info, warn};
use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::presence::ReceiptType;
use whatsapp_rust::wacore::stanza::groups::GroupNotificationAction;
use whatsapp_rust::wacore_binary::JidExt;
use whatsapp_rust::waproto::codec;

use super::{
    APP, LOOKUP, Wa, calls, is_group, kept, media, mentions, now_secs, polls, presence, stories,
};
use crate::bus::State;
use crate::notify::{self, Notification};
use crate::store::{Message, labelled, preview, status};

/// A message older than this when it reaches us was queued while we were away;
/// the phone has already shown it.
const STALE: Duration = Duration::from_secs(120);
const ON_DEMAND: i32 = 6;

pub const KINDS: &[EventKind] = &[
    EventKind::MuteUpdate,
    EventKind::ArchiveUpdate,
    EventKind::ContactUpdate,
    EventKind::MarkChatAsReadUpdate,
    EventKind::PinUpdate,
    EventKind::DeleteChatUpdate,
    EventKind::Receipt,
    EventKind::HistorySync,
    EventKind::GroupUpdate,
    EventKind::PictureUpdate,
    EventKind::PairSuccess,
    EventKind::Disconnected,
    EventKind::TemporaryBan,
    EventKind::ClientOutdated,
    EventKind::StreamReplaced,
    EventKind::IncomingCall,
    EventKind::MissedCall,
    EventKind::CallEndedElsewhere,
    EventKind::ChatPresence,
    EventKind::Presence,
    EventKind::DeleteMessageForMeUpdate,
    EventKind::UndecryptableMessage,
    EventKind::StarUpdate,
];

/// The kind of a message and the line that stands for it; `None` for what isn't a message
/// to show (key exchanges, a reaction, an edit: those are handled apart).
pub fn summary(message: &wa::Message) -> Option<(&'static str, String)> {
    if let Some(text) = message.text_content() {
        return Some(("text", text.to_string()));
    }
    let base = message.get_base_message();
    if message.is_view_once() {
        // WhatsApp keeps these from linked devices: only that there is one reaches us.
        let what = if base.video_message.is_set() {
            "video"
        } else if base.audio_message.is_set() {
            "voice message"
        } else {
            "photo"
        };
        return Some(("once", format!("View-once {what}: open it on your phone")));
    }
    let with = |what: &str, caption: Option<&str>| labelled(what, caption.unwrap_or_default());
    if let Some(image) = base.image_message.as_option() {
        return Some(("image", with("Photo", image.caption.as_deref())));
    }
    if let Some(video) = base.video_message.as_option() {
        let what = if video.gif_playback == Some(true) {
            "GIF"
        } else {
            "Video"
        };
        return Some(("video", with(what, video.caption.as_deref())));
    }
    if let Some(audio) = base.audio_message.as_option() {
        return Some(if audio.ptt == Some(true) {
            ("voice", "Voice message".to_string())
        } else {
            ("audio", "Audio".to_string())
        });
    }
    if let Some(document) = base.document_message.as_option() {
        let caption = document
            .caption
            .as_deref()
            .filter(|caption| !caption.is_empty());
        return Some((
            "document",
            with("Document", caption.or(document.file_name.as_deref())),
        ));
    }
    if base.sticker_message.as_option().is_some() {
        return Some(("sticker", "Sticker".to_string()));
    }
    if let Some(place) = base.location_message.as_option() {
        return Some((
            "location",
            with(
                "Location",
                place.name.as_deref().or(place.address.as_deref()),
            ),
        ));
    }
    if base.live_location_message.as_option().is_some() {
        return Some(("location", "Live location".to_string()));
    }
    if let Some(contact) = base.contact_message.as_option() {
        return Some(("contact", with("Contact", contact.display_name.as_deref())));
    }
    if base.contacts_array_message.as_option().is_some() {
        return Some(("contact", "Contacts".to_string()));
    }
    if let Some(poll) = polls::creation(message) {
        return Some(("poll", with("Poll", poll.name.as_deref())));
    }
    None
}

/// The message this one answers: its id when it is in this chat (not a Status), and the
/// copy of it the answer carries, as one line.
fn quoted(chat: &str, message: &wa::Message) -> (String, String) {
    let Some(context) = message.get_base_message().context_info() else {
        return Default::default();
    };
    let text = context
        .quoted_message
        .as_option()
        .and_then(summary)
        .map(|(_, text)| preview(&text))
        .unwrap_or_default();
    let elsewhere = context
        .remote_jid
        .as_deref()
        .is_some_and(|jid| !jid.is_empty() && jid != chat);
    let id = if elsewhere {
        String::new()
    } else {
        context.stanza_id.clone().unwrap_or_default()
    };
    (id, text)
}

fn has_media(kind: &str) -> bool {
    matches!(
        kind,
        "image" | "video" | "voice" | "audio" | "document" | "sticker"
    )
}

/// Whether the whole message is kept (`raw`): media to fetch, and whatever shows more than
/// its line (a place, a contact, a poll, a link's preview).
fn keeps(kind: &str, message: &wa::Message) -> bool {
    has_media(kind)
        || matches!(kind, "location" | "contact" | "poll")
        || message
            .get_base_message()
            .extended_text_message
            .as_option()
            .is_some_and(|text| {
                text.title.as_deref().is_some_and(|title| !title.is_empty())
                    || text
                        .matched_text
                        .as_deref()
                        .is_some_and(|url| !url.is_empty())
            })
}

/// The id a message's chat is kept under, with whatever was kept under its other id
/// folded in: of a person's two ids we use the hidden one wherever we know it.
async fn chat_id(
    wa: &Wa,
    client: &Client,
    source: &whatsapp_rust::types::message::MessageSource,
) -> String {
    let chat = wa.canon(client, &source.chat).await;
    if source.is_group {
        return chat;
    }
    let alt = if source.is_from_me {
        source.recipient_alt.as_ref()
    } else {
        source.sender_alt.as_ref()
    };
    match alt.map(|jid| jid.to_non_ad()) {
        Some(alt) if alt.is_lid() && !chat.ends_with("@lid") => {
            let lid = alt.to_string();
            wa.fold(&lid, source.chat.to_non_ad_string().parse().ok().as_ref())
                .await;
            lid
        }
        Some(alt) => {
            wa.fold(&chat, Some(&alt)).await;
            chat
        }
        None => chat,
    }
}

/// What to call whoever sent this (in a group, as one of its members).
fn sender_name(wa: &Wa, sender: &str, push_name: &str, group: bool) -> String {
    wa.store.name_of(sender, push_name, group)
}

pub async fn on_message(wa: &Arc<Wa>, ctx: MessageContext) {
    let source = &ctx.info.source;
    if source.chat.is_status_broadcast() {
        return stories::on_post(wa, &ctx.client, &ctx.info, &ctx.message).await;
    }
    if !kept(&source.chat) {
        return;
    }
    let chat = chat_id(wa, &ctx.client, source).await;
    let sender = source.sender.to_non_ad_string();
    if let Some(alt) = source
        .sender_alt
        .as_ref()
        .filter(|alt| alt.is_pn() && source.sender.is_lid())
    {
        let _ = wa.store.set_alias(&alt.to_non_ad_string(), &sender);
    }
    let push_name = ctx.info.push_name.as_str();
    let base = ctx.message.get_base_message();
    let fresh = now_secs() - ctx.info.timestamp.timestamp() <= STALE.as_secs() as i64;

    if let Some(protocol) = base.protocol_message.as_option() {
        use wa::message::protocol_message::Type;
        if protocol.r#type == Some(Type::EPHEMERAL_SETTING) {
            let who = if source.is_from_me {
                "You".to_string()
            } else {
                sender_name(wa, &sender, push_name, source.is_group)
            };
            let text = super::info::timer_notice(&who, protocol.ephemeral_expiration.unwrap_or(0));
            keep(
                wa,
                &ctx.client,
                &ctx.info,
                &chat,
                &wa::Message::default(),
                "notice",
                text,
            )
            .await;
        }
        return on_protocol(wa, &chat, source, protocol).await;
    }
    if let Some(pin) = base.pin_in_chat_message.as_option() {
        use wa::message::pin_in_chat_message::Type;
        let Some(target) = pin.key.as_option().and_then(|key| key.id.as_deref()) else {
            return;
        };
        let ts = ctx.info.timestamp.timestamp();
        let who = if source.is_from_me {
            "You".to_string()
        } else {
            sender_name(wa, &sender, push_name, source.is_group)
        };
        let (until, said) = if pin.r#type == Some(Type::UNPIN_FOR_ALL) {
            (0, format!("{who} unpinned a message"))
        } else {
            let lasts = ctx
                .message
                .message_context_info
                .as_option()
                .and_then(|info| info.message_add_on_duration_in_secs)
                .map_or(super::pins::DEFAULT_S, i64::from);
            (ts + lasts, format!("{who} pinned a message"))
        };
        let _ = wa.store.set_pin(&chat, target, until, ts);
        return super::pins::tell(wa, &chat, ctx.info.id.as_ref(), ts, &said).await;
    }
    if let Some(update) = base.poll_update_message.as_option() {
        let ts_ms = ctx.info.timestamp.timestamp_millis();
        return polls::on_vote(
            wa,
            &ctx.client,
            &chat,
            &source.sender,
            source.is_from_me,
            update,
            ts_ms,
        )
        .await;
    }
    if let Some(reaction) = base.reaction_message.as_option() {
        // A reaction is kept on its message, not as one; only one to something of ours calls for you.
        let emoji = reaction.text.as_deref().unwrap_or("");
        let Some(key) = reaction.key.as_option() else {
            return;
        };
        let Some(target) = key.id.as_deref() else {
            return;
        };
        let by = if source.is_from_me {
            ""
        } else {
            sender.as_str()
        };
        if wa
            .store
            .set_reaction(&chat, target, by, emoji)
            .unwrap_or(false)
            && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(&chat, target))
        {
            bus.message(&chat, shown).await;
        }
        let to_mine = key.from_me == Some(true);
        if to_mine
            && !emoji.is_empty()
            && !source.is_from_me
            && fresh
            && !wa.on_screen(&chat)
            && !wa.store.muted(&chat)
        {
            let who = sender_name(wa, &sender, push_name, source.is_group);
            announce(
                wa,
                &ctx.client,
                &chat,
                source.is_group,
                &who,
                format!("Reacted {emoji} to your message"),
            )
            .await;
        }
        return;
    }
    if let Some(seconds) = ctx.ephemeral_expiration {
        let _ = wa.store.set_expiration(&chat, source.is_group, seconds);
    }
    // A photo of an album comes wrapped as the album's child: it is shown as itself.
    let child = album_child(&ctx.message);
    let message = child.as_deref().unwrap_or(&ctx.message);
    let Some((kind, text)) = summary(message) else {
        return;
    };
    keep(wa, &ctx.client, &ctx.info, &chat, message, kind, text).await;
}

/// The photo or video an album's message carries, unwrapped, with the album it's in (where
/// that's said on the wrapper, it's moved onto the photo: the photo is what's kept).
fn album_child(message: &wa::Message) -> Option<std::borrow::Cow<'_, wa::Message>> {
    let child = message
        .associated_child_message
        .as_option()?
        .message
        .as_option()?;
    let association = |m: &wa::Message| {
        m.message_context_info
            .as_option()
            .and_then(|c| c.message_association.as_option())
            .cloned()
    };
    match (association(child), association(message)) {
        (None, Some(outer)) => {
            let mut child = child.clone();
            let mut context = child
                .message_context_info
                .as_option()
                .cloned()
                .unwrap_or_default();
            context.message_association = whatsapp_rust::buffa::MessageField::some(outer);
            child.message_context_info = whatsapp_rust::buffa::MessageField::some(context);
            Some(std::borrow::Cow::Owned(child))
        }
        _ => Some(std::borrow::Cow::Borrowed(child)),
    }
}

/// The album a photo or video was sent in (the id of the album's own message), or "".
pub fn album_of(message: &wa::Message) -> String {
    use wa::message_association::AssociationType;
    message
        .message_context_info
        .as_option()
        .and_then(|c| c.message_association.as_option())
        .filter(|a| a.association_type == Some(AssociationType::MEDIA_ALBUM))
        .and_then(|a| a.parent_message_key.as_option())
        .and_then(|key| key.id.clone())
        .unwrap_or_default()
}

/// A message to show: kept, told to the shell, and announced if it calls for you.
async fn keep(
    wa: &Arc<Wa>,
    client: &Arc<Client>,
    info: &MessageInfo,
    chat: &str,
    content: &wa::Message,
    kind: &'static str,
    text: String,
) {
    let source = &info.source;
    let sender = source.sender.to_non_ad_string();
    let push_name = info.push_name.as_str();
    let fresh = now_secs() - info.timestamp.timestamp() <= STALE.as_secs() as i64;
    let id = info.id.to_string();
    let raw = keeps(kind, content).then(|| codec::message_to_vec(content));
    let quoted = quoted(chat, content);
    let message = Message {
        chat,
        id: &id,
        sender: &sender,
        sender_name: push_name,
        from_me: source.is_from_me,
        ts: info.timestamp.timestamp(),
        kind,
        text: &text,
        quoted: &quoted.1,
        quoted_id: &quoted.0,
        status: status::SENT,
        raw: raw.as_deref(),
    };
    let viewing = wa.on_screen(chat);
    match wa.store.add_message(&message, source.is_group, true) {
        Ok(true) => {}
        Ok(false) => return,
        Err(e) => return error!("storing a message: {e}"),
    }
    // One that names you (in a group: or everyone, or answers you) reaches you even muted.
    let for_you = !source.is_from_me && mentions::names_you(client, content, source.is_group);
    if for_you && !viewing {
        let _ = wa.store.set_mentioned(chat);
    }
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &id)) {
        bus.message(chat, shown).await;
    }
    if kind == "notice" {
        return; // (a line about the chat: nothing to fetch, nobody to tell)
    }
    if source.is_from_me {
        // Answered from the phone: whatever we were showing for this chat is seen.
        wa.notes.forget(chat).await;
    }
    if raw.is_some() && fresh && media::fetch_unasked(content) {
        // A small photo is fetched now, so it's there when the chat is opened.
        let (wa, chat, id) = (wa.clone(), chat.to_string(), id.clone());
        // (the message is announced again once it has it)
        tokio::spawn(async move {
            let _ = media::fetch(&wa, &chat, &id, media::Ask::Unasked).await;
        });
    }
    if source.is_from_me || !fresh || viewing || (wa.store.muted(chat) && !for_you) {
        return;
    }
    let who = sender_name(wa, &sender, push_name, source.is_group);
    announce(
        wa,
        client,
        chat,
        source.is_group,
        &who,
        wa.store.named(&text, source.is_group),
    )
    .await;
}

/// A message WhatsApp keeps from linked devices (a view-once photo, video or voice
/// message): only that there is one reaches us, and it is shown as that.
pub async fn on_unavailable(wa: &Arc<Wa>, client: &Arc<Client>, info: &MessageInfo) {
    if !kept(&info.source.chat) {
        return;
    }
    let chat = chat_id(wa, client, &info.source).await;
    let text = "View-once message: open it on your phone".to_string();
    keep(
        wa,
        client,
        info,
        &chat,
        &wa::Message::default(),
        "once",
        text,
    )
    .await;
}

/// A notification for `chat`: a person's is titled with their name, a group's with the
/// group's, each line then saying who.
async fn announce(wa: &Wa, client: &Client, chat: &str, group: bool, who: &str, text: String) {
    let Ok(jid) = chat.parse::<Jid>() else { return };
    let (title, line, picture) = if group {
        let (name, picture) = tokio::join!(
            group_name(wa, client, &jid),
            media::picture(wa, client, &jid)
        );
        let first = who.split_whitespace().next().unwrap_or(who);
        (
            name.unwrap_or_else(|| "Group".to_string()),
            format!("{first}: {text}"),
            picture,
        )
    } else {
        (
            who.to_string(),
            text,
            media::picture(wa, client, &jid).await,
        )
    };
    wa.notes.show(chat, &title, line, picture.as_deref()).await;
}

async fn group_name(wa: &Wa, client: &Client, chat: &Jid) -> Option<String> {
    let id = chat.to_string();
    if let Some(name) = wa.store.group_name(&id) {
        return Some(name);
    }
    let meta = tokio::time::timeout(LOOKUP, client.groups().fetch_metadata(chat)).await;
    let name = meta.ok()?.ok()?.subject?;
    let _ = wa
        .store
        .describe_chat(&id, true, Some(&name), None, None, None);
    Some(name)
}

/// A message about another message: it was deleted for everyone, or edited.
async fn on_protocol(
    wa: &Wa,
    chat: &str,
    source: &whatsapp_rust::types::message::MessageSource,
    protocol: &wa::message::ProtocolMessage,
) {
    use wa::message::protocol_message::Type;
    if protocol.r#type == Some(Type::EPHEMERAL_SETTING) {
        let _ = wa.store.set_expiration(
            chat,
            is_group(chat),
            protocol.ephemeral_expiration.unwrap_or(0),
        );
        if let (Some(bus), Ok(Some(changed))) = (wa.bus(), wa.store.chat(chat)) {
            bus.chat_changed(&changed.id).await;
        }
        return;
    }
    let Some(target) = protocol.key.as_option().and_then(|key| key.id.as_deref()) else {
        return;
    };
    match protocol.r#type {
        Some(Type::REVOKE) => super::actions::revoked(wa, chat, target).await,
        Some(Type::MESSAGE_EDIT) => {
            let Some((_, text)) = protocol.edited_message.as_option().and_then(summary) else {
                return;
            };
            let Ok(Some(was)) = wa.store.message(chat, target) else {
                return;
            };
            if was.kind == "deleted" || !same_sender(&was, source) {
                return;
            }
            if wa.store.edit_message(chat, target, &text).unwrap_or(false)
                && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, target))
            {
                bus.message(chat, shown).await;
            }
        }
        _ => {}
    }
}

fn same_sender(
    was: &crate::store::Shown,
    source: &whatsapp_rust::types::message::MessageSource,
) -> bool {
    if was.me || source.is_from_me {
        return was.me && source.is_from_me;
    }
    was.sender == source.sender.to_non_ad_string()
        || source
            .sender_alt
            .as_ref()
            .is_some_and(|alt| was.sender == alt.to_non_ad_string())
}

/// Mute end as WhatsApp gives it (seconds or ms, 0 or absent for none) -> ours (ms, -1 forever).
fn mute_ms(muted: bool, end: Option<i64>) -> i64 {
    match (muted, end) {
        (false, _) => 0,
        (true, Some(end)) if end > 100_000_000_000 => end,
        (true, Some(end)) if end > 0 => end * 1000,
        (true, _) => -1,
    }
}

/// How far a message of ours had got, as the phone's history says it.
fn history_status(info: &wa::WebMessageInfo) -> u32 {
    use wa::web_message_info::Status;
    match info.status {
        Some(Status::READ | Status::PLAYED) => status::READ,
        Some(Status::DELIVERY_ACK) => status::DELIVERED,
        Some(Status::ERROR) => status::FAILED,
        _ => status::SENT,
    }
}

/// For someone we have no name for, at least learn their number, if the client knows it.
pub async fn know_number(wa: &Wa, client: &Client, lid: &str) {
    if !lid.ends_with("@lid") || wa.store.has_number(lid) {
        return;
    }
    if let Ok(jid) = lid.parse::<Jid>()
        && let Ok(Some(entry)) = client.get_lid_pn_entry(&jid).await
    {
        let _ = wa
            .store
            .set_alias(&Jid::pn(&*entry.phone_number).to_string(), lid);
    }
}

/// Stores a chunk of history; returns the chats it touched.
async fn on_history(
    wa: &Wa,
    client: &Client,
    history: &wa::HistorySync,
) -> anyhow::Result<Vec<String>> {
    let mut chats = Vec::new();
    stories::from_history(wa, client, &history.status_v3_messages).await;
    for conversation in &history.conversations {
        let Ok(jid) = conversation.id.parse::<Jid>() else {
            continue;
        };
        if jid.is_status_broadcast() {
            // the day's Status posts, asked of the phone (MoreHistory on status@broadcast)
            let posts: Vec<wa::WebMessageInfo> = conversation
                .messages
                .iter()
                .filter_map(|e| e.message.as_option().cloned())
                .collect();
            info!("history: {} Status posts from the phone", posts.len());
            stories::from_history(wa, client, &posts).await;
            chats.push(conversation.id.clone());
            continue;
        }
        if !kept(&jid) {
            continue;
        }
        let chat = wa.canon(client, &jid).await;
        let chat = chat.as_str();
        if chat != conversation.id {
            wa.store.merge_chat(&conversation.id, chat)?;
        }
        let group = is_group(chat);
        let muted = conversation
            .mute_end_time
            .map(|end| mute_ms(end != 0, Some(end as i64)));
        wa.store.describe_chat(
            chat,
            group,
            conversation.name.as_deref(),
            conversation.unread_count,
            muted,
            conversation.archived,
        )?;
        if let Some(seconds) = conversation.ephemeral_expiration {
            wa.store.set_expiration(chat, group, seconds)?;
        }
        if let Some(pinned) = conversation.pinned {
            wa.store.set_pinned(chat, group, i64::from(pinned))?;
        }
        if conversation.marked_as_unread == Some(true) {
            wa.store.set_marked(chat, group, true)?;
        }
        if !group && let Some(name) = conversation.name.as_deref() {
            wa.store.set_person(chat, Some(name), None)?;
        }
        for entry in &conversation.messages {
            let Some(info) = entry.message.as_option() else {
                continue;
            };
            let (Some(key), Some(message)) = (info.key.as_option(), info.message.as_option())
            else {
                continue;
            };
            let child = album_child(message);
            let message = child.as_deref().unwrap_or(message);
            let (Some(id), Some((kind, text))) = (key.id.as_deref(), summary(message)) else {
                continue;
            };
            let from_me = key.from_me == Some(true);
            let sender = key.participant.as_deref().or(info.participant.as_deref());
            let sender = match sender {
                Some(sender) => {
                    let sender = wa.canon_str(client, sender).await;
                    know_number(wa, client, &sender).await;
                    sender
                }
                None if from_me => String::new(),
                None => chat.to_string(),
            };
            let raw = if kind == "poll" {
                Some(polls::with_secret(message, info.message_secret.as_deref()))
            } else {
                keeps(kind, message).then(|| codec::message_to_vec(message))
            };
            let quoted = quoted(chat, message);
            let message = Message {
                chat,
                id,
                sender: &sender,
                sender_name: info.push_name.as_deref().unwrap_or(""),
                from_me,
                ts: info.message_timestamp.unwrap_or(0) as i64,
                kind,
                text: &text,
                quoted: &quoted.1,
                quoted_id: &quoted.0,
                status: if from_me {
                    history_status(info)
                } else {
                    status::SENT
                },
                raw: raw.as_deref(),
            };
            wa.store.add_message(&message, group, false)?;
            if kind == "poll" {
                polls::from_history(wa, client, chat, id, &info.poll_updates).await;
            }
            for reaction in &info.reactions {
                let Some(emoji) = reaction.text.as_deref() else {
                    continue;
                };
                let from_me = reaction
                    .key
                    .as_option()
                    .is_some_and(|key| key.from_me == Some(true));
                let by = reaction
                    .key
                    .as_option()
                    .and_then(|key| key.participant.as_deref());
                let by = match (from_me, by) {
                    (true, _) => String::new(),
                    (false, Some(by)) => wa.canon_str(client, by).await,
                    (false, None) => chat.to_string(),
                };
                wa.store.set_reaction(chat, id, &by, emoji)?;
            }
        }
        chats.push(chat.to_string());
    }
    for name in &history.pushnames {
        if let (Some(id), Some(push_name)) = (name.id.as_deref(), name.pushname.as_deref()) {
            wa.store
                .set_person(&wa.canon_str(client, id).await, None, Some(push_name))?;
            wa.store.set_person(id, None, Some(push_name))?;
        }
    }
    Ok(chats)
}

pub async fn on_event(wa: &Arc<Wa>, client: &Arc<Client>, event: &Event) {
    let chat = match event {
        Event::MuteUpdate(update) => {
            let muted = mute_ms(
                update.action.muted == Some(true),
                update.action.mute_end_timestamp,
            );
            let chat = wa.canon(client, &update.jid).await;
            let _ = wa
                .store
                .describe_chat(&chat, is_group(&chat), None, None, Some(muted), None);
            chat
        }
        Event::ArchiveUpdate(update) => {
            let chat = wa.canon(client, &update.jid).await;
            let _ = wa.store.describe_chat(
                &chat,
                is_group(&chat),
                None,
                None,
                None,
                update.action.archived,
            );
            chat
        }
        Event::ContactUpdate(update) => {
            let Some(name) = update
                .action
                .full_name
                .as_deref()
                .or(update.action.first_name.as_deref())
            else {
                return;
            };
            // The same person has a phone-number id and a hidden one; write the name under each.
            let primary = update.jid.to_non_ad_string();
            for id in [
                Some(primary.as_str()),
                update.action.lid_jid.as_deref(),
                update.action.pn_jid.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                let _ = wa.store.set_person(id, Some(name), None);
            }
            let chat = wa.canon(client, &update.jid).await;
            let ids = [
                Some(primary.as_str()),
                Some(chat.as_str()),
                update.action.lid_jid.as_deref(),
                update.action.pn_jid.as_deref(),
            ];
            let lid = ids.iter().flatten().find(|id| id.ends_with("@lid"));
            let pn = ids
                .iter()
                .flatten()
                .find(|id| id.ends_with("@s.whatsapp.net"));
            if let (Some(lid), Some(pn)) = (lid, pn) {
                let _ = wa.store.merge_chat(pn, lid);
            }
            if update.from_full_sync {
                return; // hundreds at once: the lists are reloaded when the sync is done
            }
            chat
        }
        Event::MarkChatAsReadUpdate(update) if update.action.read == Some(true) => {
            let chat = wa.canon(client, &update.jid).await;
            let _ = wa.store.set_read(&chat);
            wa.notes.forget(&chat).await;
            chat
        }
        Event::MarkChatAsReadUpdate(update) if update.action.read == Some(false) => {
            let chat = wa.canon(client, &update.jid).await;
            let _ = wa.store.set_marked(&chat, is_group(&chat), true);
            chat
        }
        Event::PinUpdate(update) => {
            let chat = wa.canon(client, &update.jid).await;
            let since = if update.action.pinned == Some(true) {
                update.timestamp.timestamp()
            } else {
                0
            };
            let _ = wa.store.set_pinned(&chat, is_group(&chat), since);
            chat
        }
        Event::DeleteChatUpdate(update) => {
            let chat = wa.canon(client, &update.jid).await;
            let _ = wa.store.delete_chat(&chat);
            wa.notes.forget(&chat).await;
            if let Some(bus) = wa.bus() {
                bus.history("").await;
                bus.unread_changed().await;
            }
            return;
        }
        Event::Receipt(receipt) if receipt.source.chat.is_status_broadcast() => {
            let ids: Vec<String> = receipt
                .message_ids
                .iter()
                .map(|id| id.to_string())
                .collect();
            match receipt.r#type {
                // one of theirs, seen on the phone
                ReceiptType::ReadSelf | ReceiptType::PlayedSelf => {
                    stories::seen_elsewhere(wa, &ids).await
                }
                // one of ours, seen by someone
                ReceiptType::Read | ReceiptType::Played | ReceiptType::Delivered
                    if !receipt.source.is_from_me =>
                {
                    let what = match receipt.r#type {
                        ReceiptType::Delivered => status::DELIVERED,
                        ReceiptType::Read => status::READ,
                        _ => status::PLAYED,
                    };
                    let viewer = wa.canon(client, &receipt.source.sender).await;
                    stories::saw_ours(wa, &viewer, &ids, what, receipt.timestamp.timestamp());
                }
                _ => {}
            }
            return;
        }
        Event::Receipt(receipt) => {
            let chat = wa.canon(client, &receipt.source.chat).await;
            match receipt.r#type {
                // Read on the phone or another linked device.
                ReceiptType::ReadSelf => {
                    let _ = wa.store.set_read(&chat);
                    wa.notes.forget(&chat).await;
                    chat
                }
                ReceiptType::Delivered | ReceiptType::Read | ReceiptType::Played => {
                    // each person's own, for message info (in a group, the member's)
                    let group = is_group(&chat);
                    let who = if group {
                        receipt.source.sender.to_non_ad_string()
                    } else {
                        chat.clone()
                    };
                    let what = match receipt.r#type {
                        ReceiptType::Delivered => status::DELIVERED,
                        ReceiptType::Read => status::READ,
                        _ => status::PLAYED,
                    };
                    let at = receipt.timestamp.timestamp();
                    for id in &receipt.message_ids {
                        let _ = wa.store.add_receipt(&chat, id.as_ref(), &who, what, at);
                    }
                    // In a group one member's receipt isn't everyone's: read once all have.
                    let size = if group && what != status::DELIVERED {
                        mentions::group_size(wa, &chat).await
                    } else {
                        None
                    };
                    for id in &receipt.message_ids {
                        let id = id.to_string();
                        let reached = match what {
                            status::DELIVERED => status::DELIVERED,
                            _ if !group => status::READ,
                            _ => match size {
                                Some(size) if wa.store.readers(&chat, &id).unwrap_or(0) >= size => {
                                    status::READ
                                }
                                _ => status::DELIVERED,
                            },
                        };
                        if wa.store.set_status(&chat, &id, reached).unwrap_or(false)
                            && let Some(bus) = wa.bus()
                        {
                            bus.status(&chat, &id, reached).await;
                        }
                    }
                    return;
                }
                _ => return,
            }
        }
        Event::HistorySync(lazy) => {
            let Some(history) = lazy.get() else {
                return warn!("a history chunk could not be read");
            };
            match on_history(wa, client, history).await {
                Ok(chats) => {
                    info!("history: {} chats", chats.len());
                    if let Some(bus) = wa.bus() {
                        if lazy.sync_type() == ON_DEMAND {
                            for chat in &chats {
                                bus.history(chat).await;
                            }
                        } else {
                            bus.history("").await;
                            bus.unread_changed().await;
                        }
                    }
                }
                Err(e) => error!("storing history: {e}"),
            }
            return;
        }
        Event::GroupUpdate(update) => {
            let chat = update.group_jid.to_string();
            match update.action.as_ref() {
                GroupNotificationAction::Subject { subject, .. } => {
                    let _ = wa
                        .store
                        .describe_chat(&chat, true, Some(subject), None, None, None);
                }
                // an admin changed the group's disappearing messages (0: off)
                GroupNotificationAction::Ephemeral { expiration, .. } => {
                    if wa.store.expiration(&chat) == *expiration {
                        return;
                    }
                    let _ = wa.store.set_expiration(&chat, true, *expiration);
                    let text = super::info::timer_notice("Someone", *expiration);
                    let id = super::info::notice_id("timer");
                    super::pins::tell(wa, &chat, &id, now_secs(), &text).await;
                    return;
                }
                _ => return,
            }
            chat
        }
        Event::PictureUpdate(update) => {
            let chat = wa.canon(client, &update.jid).await;
            media::forget_picture(&wa.pictures, &chat);
            let (wa, client, chat) = (wa.clone(), client.clone(), chat.clone());
            tokio::spawn(async move {
                if let Ok(jid) = chat.parse::<Jid>() {
                    media::picture(&wa, &client, &jid).await;
                    wa.changed(&chat).await;
                }
            });
            return;
        }
        Event::PairSuccess(_) => return wa.set_state(State::Connecting, "").await,
        Event::Disconnected(why) => {
            if !*wa.leaving.lock().unwrap() && client.pn().is_some() {
                info!("disconnected ({:?}); reconnecting", why.reason);
                wa.set_state(State::Connecting, "").await;
            }
            return;
        }
        Event::TemporaryBan(ban) => {
            error!(
                "WhatsApp has suspended this account for {:?}: {:?}",
                ban.expire, ban.message
            );
            let hours = (ban.expire.num_seconds().max(0) as u64).div_ceil(3600);
            let body = format!(
                "WhatsApp has paused this account for about {hours} h. Using it only on the phone until then is the safe thing to do."
            );
            let _ = notify::send(Notification {
                app: APP,
                icon: "dialog-warning",
                title: "WhatsApp paused this account",
                body: &body,
                critical: true,
                ..Default::default()
            })
            .await;
            return;
        }
        Event::ClientOutdated(_) => {
            error!("WhatsApp says this client is too old to connect");
            let _ = notify::send(Notification {
                app: APP,
                icon: "dialog-warning",
                title: "WhatsApp needs an update here",
                body: "It no longer accepts this version of the inbox. Messages still reach your phone.",
                critical: true,
                ..Default::default()
            })
            .await;
            return;
        }
        Event::IncomingCall(_) | Event::MissedCall(_) | Event::CallEndedElsewhere(_) => {
            return calls::on_event(wa, client, event).await;
        }
        Event::ChatPresence(update) => return presence::on_activity(wa, client, update).await,
        Event::Presence(update) => return presence::on_presence(wa, client, update).await,
        Event::StarUpdate(update) => {
            // starred or unstarred on another of our devices
            let chat = wa.canon(client, &update.chat_jid).await;
            let starred = update.action.starred == Some(true);
            if wa
                .store
                .set_starred(&chat, &update.message_id, starred)
                .unwrap_or(false)
                && let (Some(bus), Ok(Some(shown))) =
                    (wa.bus(), wa.store.message(&chat, &update.message_id))
            {
                bus.message(&chat, shown).await;
            }
            return;
        }
        Event::UndecryptableMessage(lost) => {
            use whatsapp_rust::wacore::types::events::UnavailableType;
            if lost.is_unavailable && matches!(lost.unavailable_type, UnavailableType::ViewOnce) {
                on_unavailable(wa, client, &lost.info).await;
            }
            return;
        }
        Event::DeleteMessageForMeUpdate(update) => {
            // Deleted on another of our devices, for us alone.
            let chat = wa.canon(client, &update.chat_jid).await;
            return super::actions::gone(wa, &chat, &update.message_id).await;
        }
        Event::UserStatusMuteUpdate(update) => {
            // someone's Status muted (or not) on another of our devices: kept under both of their
            // ids (number and hidden one), as their posts may carry either
            let ids = super::stories::ids_of(client, &update.jid).await;
            super::stories::set_muted(wa, &ids, update.muted);
            return;
        }
        Event::StreamReplaced(_) => {
            // Two of us on one session can't both stay: the newer has it, and we go quietly.
            warn!("another program connected with this session; leaving it to that one");
            std::process::exit(0);
        }
        _ => return,
    };
    wa.changed(&chat).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mutes() {
        assert_eq!(mute_ms(false, Some(5)), 0);
        assert_eq!(mute_ms(true, None), -1);
        assert_eq!(mute_ms(true, Some(-1)), -1);
        assert_eq!(mute_ms(true, Some(1_800_000_000)), 1_800_000_000_000);
        assert_eq!(mute_ms(true, Some(1_800_000_000_000)), 1_800_000_000_000);
    }

    #[test]
    fn summaries() {
        assert_eq!(
            summary(&wa::Message::text("hi")),
            Some(("text", "hi".to_string()))
        );
        assert_eq!(summary(&wa::Message::default()), None);
        let mut image = wa::message::ImageMessage::default();
        image.caption = Some("the hills".to_string());
        let mut photo = wa::Message::default();
        photo.image_message = MessageField::some(image);
        assert_eq!(
            summary(&photo),
            Some(("image", "Photo: the hills".to_string()))
        );
        let mut audio = wa::message::AudioMessage::default();
        audio.ptt = Some(true);
        let mut voice = wa::Message::default();
        voice.audio_message = MessageField::some(audio);
        assert_eq!(
            summary(&voice),
            Some(("voice", "Voice message".to_string()))
        );
        // what's kept of a media message comes back as the same message
        let again = codec::message_decode(&codec::message_to_vec(&photo)).unwrap();
        assert_eq!(
            summary(&again),
            Some(("image", "Photo: the hills".to_string()))
        );
        assert!(has_media("voice") && !has_media("text"));
    }
}
