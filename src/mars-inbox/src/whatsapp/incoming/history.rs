use anyhow::Result;
use log::{error, info, warn};
use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::events::LazyHistorySync;
use whatsapp_rust::wacore_binary::JidExt;
use whatsapp_rust::waproto::codec;

use super::album;
use super::identity::know_number;
use super::mute::mute_ms;
use super::summary::{keeps, quoted, summary};
use crate::store::{ChatFacts, Message, status};
use crate::whatsapp::{Wa, is_group, kept, polls, stories};

const ON_DEMAND_SYNC: i32 = 6;

pub(super) async fn on_sync(wa: &Wa, client: &Client, lazy: &LazyHistorySync) {
    let Some(history) = lazy.get() else {
        return warn!("a history chunk could not be read");
    };
    match on_history(wa, client, history).await {
        Ok(chats) => {
            info!("history: {} chats", chats.len());
            if let Some(bus) = wa.bus() {
                if lazy.sync_type() == ON_DEMAND_SYNC {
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
}

async fn on_history(wa: &Wa, client: &Client, history: &wa::HistorySync) -> Result<Vec<String>> {
    let mut chats = Vec::new();
    stories::from_history(wa, client, &history.status_v3_messages).await;
    for conversation in &history.conversations {
        let Ok(jid) = conversation.id.parse::<Jid>() else {
            continue;
        };
        if jid.is_status_broadcast() {
            chats.push(status_posts(wa, client, conversation).await);
            continue;
        }
        if !kept(&jid) {
            continue;
        }
        chats.push(store_conversation(wa, client, &jid, conversation).await?);
    }
    store_push_names(wa, client, &history.pushnames).await?;
    Ok(chats)
}

async fn status_posts(wa: &Wa, client: &Client, conversation: &wa::Conversation) -> String {
    let posts: Vec<wa::WebMessageInfo> = conversation
        .messages
        .iter()
        .filter_map(|e| e.message.as_option().cloned())
        .collect();
    info!("history: {} Status posts from the phone", posts.len());
    stories::from_history(wa, client, &posts).await;
    conversation.id.clone()
}

async fn store_conversation(
    wa: &Wa,
    client: &Client,
    jid: &Jid,
    conversation: &wa::Conversation,
) -> Result<String> {
    let chat = wa.canon(client, jid).await;
    let chat = chat.as_str();
    if chat != conversation.id {
        wa.store.merge_chat(&conversation.id, chat)?;
    }
    describe_conversation(wa, chat, conversation)?;
    for entry in &conversation.messages {
        let Some(info) = entry.message.as_option() else {
            continue;
        };
        store_message(wa, client, chat, info).await?;
    }
    Ok(chat.to_string())
}

fn describe_conversation(wa: &Wa, chat: &str, conversation: &wa::Conversation) -> Result<()> {
    let group = is_group(chat);
    let muted = conversation
        .mute_end_time
        .map(|end| mute_ms(end != 0, Some(i64::try_from(end).unwrap_or(i64::MAX))));
    wa.store.describe_chat(
        chat,
        group,
        ChatFacts {
            name: conversation.name.as_deref(),
            unread: conversation.unread_count,
            muted_until: muted,
            archived: conversation.archived,
        },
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
    Ok(())
}

async fn store_message(
    wa: &Wa,
    client: &Client,
    chat: &str,
    info: &wa::WebMessageInfo,
) -> Result<()> {
    let (Some(key), Some(message)) = (info.key.as_option(), info.message.as_option()) else {
        return Ok(());
    };
    let child = album::child(message);
    let message = child.as_deref().unwrap_or(message);
    let (Some(id), Some((kind, text))) = (key.id.as_deref(), summary(message)) else {
        return Ok(());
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
    let stored = Message {
        chat,
        id,
        sender: &sender,
        sender_name: info.push_name.as_deref().unwrap_or(""),
        from_me,
        ts: i64::try_from(info.message_timestamp.unwrap_or(0)).unwrap_or(i64::MAX),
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
    wa.store.add_message(stored, is_group(chat), false)?;
    if kind == "poll" {
        polls::from_history(wa, client, chat, id, &info.poll_updates).await;
    }
    store_reactions(wa, client, chat, id, &info.reactions).await
}

async fn store_reactions(
    wa: &Wa,
    client: &Client,
    chat: &str,
    id: &str,
    reactions: &[wa::Reaction],
) -> Result<()> {
    for reaction in reactions {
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
    Ok(())
}

async fn store_push_names(wa: &Wa, client: &Client, names: &[wa::Pushname]) -> Result<()> {
    for name in names {
        if let (Some(id), Some(push_name)) = (name.id.as_deref(), name.pushname.as_deref()) {
            wa.store
                .set_person(&wa.canon_str(client, id).await, None, Some(push_name))?;
            wa.store.set_person(id, None, Some(push_name))?;
        }
    }
    Ok(())
}

fn history_status(info: &wa::WebMessageInfo) -> u32 {
    use wa::web_message_info::Status;
    match info.status {
        Some(Status::READ | Status::PLAYED) => status::READ,
        Some(Status::DELIVERY_ACK) => status::DELIVERED,
        Some(Status::ERROR) => status::FAILED,
        _ => status::SENT,
    }
}
