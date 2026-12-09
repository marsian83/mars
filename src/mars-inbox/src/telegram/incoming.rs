//! What Telegram tells us as it happens: messages new, changed and deleted, read up to
//! where (here and by them), typing, reactions, and chat settings changed elsewhere.

use std::sync::Arc;
use std::time::Duration;

use grammers_client::message::Message;
use grammers_client::update::Update;
use grammers_session::types::PeerId;
use grammers_tl_types as tl;
use log::warn;

use super::Tg;
use super::sync::{self, chat_id};
use crate::store::{preview, status};

/// Older than this when it reaches us (caught up after being away): kept, not announced.
const STALE: Duration = Duration::from_secs(10 * 60);
/// Telegram repeats "typing" every few seconds while it lasts and says nothing when it ends.
pub const TYPING_FOR: Duration = Duration::from_secs(6);

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub async fn on_update(tg: &Arc<Tg>, update: Update) {
    match update {
        Update::NewMessage(message) => on_message(tg, &message).await,
        Update::MessageEdited(message) => on_edit(tg, &message).await,
        Update::MessageDeleted(deletion) => {
            let ids: Vec<String> = deletion.messages().iter().map(i32::to_string).collect();
            for id in ids {
                let chats = match deletion.channel_id() {
                    Some(channel) => vec![chat_id(PeerId::channel_unchecked(channel))],
                    // (outside channels a message's number is the account's own: one chat holds it)
                    None => tg.store.chats_with(&id, "-100").unwrap_or_default(),
                };
                for chat in chats {
                    if tg.store.delete_message(&chat, &id).unwrap_or(false) {
                        tg.deleted(&chat, &id).await;
                    }
                }
            }
        }
        Update::Raw(raw) => on_raw(tg, raw.raw).await,
        _ => {}
    }
}

/// A message's reactions from the message itself, into the store.
pub(super) fn reactions_of(tg: &Tg, chat: &str, raw: &tl::enums::Message) -> bool {
    let tl::enums::Message::Message(message) = raw else {
        return false;
    };
    let Some(tl::enums::MessageReactions::Reactions(reactions)) = &message.reactions else {
        return false;
    };
    set_reactions(tg, chat, &message.id.to_string(), reactions)
}

/// A message as Telegram holds it (new, or fetched from history) names every reaction it
/// has: one naming none has none left. An edit may leave them out, so it goes by `reactions_of`.
pub(super) fn all_reactions_of(tg: &Tg, chat: &str, raw: &tl::enums::Message) -> bool {
    let tl::enums::Message::Message(message) = raw else {
        return false;
    };
    match &message.reactions {
        Some(tl::enums::MessageReactions::Reactions(reactions)) => {
            set_reactions(tg, chat, &message.id.to_string(), reactions)
        }
        None => tg
            .store
            .set_reactions(chat, &message.id.to_string(), &[])
            .unwrap_or(false),
    }
}

/// Telegram names its reactions without the emoji-style mark (U+FE0F): its heart is "❤",
/// which draws as a plain outline. Shown with the mark ("❤️"), as the shell's own are.
pub fn as_emoji(emoticon: &str) -> String {
    let mut out = String::new();
    let mut chars = emoticon.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        // (symbols and dingbats draw as text unless marked; later emoji are emoji anyway)
        if ('\u{2100}'..='\u{33ff}').contains(&c) && chars.peek() != Some(&'\u{fe0f}') {
            out.push('\u{fe0f}');
        }
    }
    out
}

pub(super) fn emoji_of(reaction: &tl::enums::Reaction) -> Option<String> {
    match reaction {
        tl::enums::Reaction::Emoji(emoji) => Some(as_emoji(&emoji.emoticon)),
        tl::enums::Reaction::Paid => Some("⭐".to_string()),
        // (a custom emoji is a sticker of its own: shown as the plain heart it stands in for)
        tl::enums::Reaction::CustomEmoji(_) => Some("❤️".to_string()),
        _ => None,
    }
}

/// Telegram tells reactions as counts (and who, only in small chats): each becomes a row,
/// ours under "" and the others' under stand-in senders, so the store counts them as told.
/// A "min" update (big channels) doesn't say which is ours: the one we hold stays ours.
fn set_reactions(
    tg: &Tg,
    chat: &str,
    message: &str,
    reactions: &tl::types::MessageReactions,
) -> bool {
    let held = if reactions.min {
        tg.store.own_reaction(chat, message)
    } else {
        None
    };
    let mut rows = Vec::new();
    for tl::enums::ReactionCount::Count(count) in &reactions.results {
        let Some(emoji) = emoji_of(&count.reaction) else {
            continue;
        };
        let mut others = count.count;
        let ours = if reactions.min {
            held.as_deref() == Some(emoji.as_str())
        } else {
            count.chosen_order.is_some()
        };
        if ours && others > 0 {
            rows.push((String::new(), emoji.clone()));
            others -= 1;
        }
        for i in 0..others.clamp(0, 99) {
            rows.push((format!("#{emoji}#{i}"), emoji.clone()));
        }
    }
    tg.store
        .set_reactions(chat, message, &rows)
        .unwrap_or(false)
}

pub(super) async fn on_reactions(tg: &Tg, update: tl::types::UpdateMessageReactions) {
    let chat = chat_id(PeerId::from(update.peer));
    let tl::enums::MessageReactions::Reactions(reactions) = update.reactions;
    let id = update.msg_id.to_string();
    if set_reactions(tg, &chat, &id, &reactions) {
        tg.announce_message(&chat, &id).await;
    }
}

async fn on_message(tg: &Arc<Tg>, message: &Message) {
    let chat = chat_id(message.peer_id());
    let added = match sync::keep(tg, message, true) {
        Ok(added) => added,
        Err(e) => {
            warn!("keeping a message of {chat}: {e}");
            return;
        }
    };
    if !added {
        return;
    }
    tg.announce_message(&chat, &message.id().to_string()).await;
    if sync::mine(tg, message) {
        // (answered from another device: its notification has nothing left to say)
        tg.notes.forget(&chat).await;
        return;
    }
    if message.mentioned() {
        let _ = tg.store.set_mentioned(&chat);
    }
    tg.chat_changed(&chat).await;
    let fresh = now() - message.date().as_second() <= STALE.as_secs() as i64;
    let calls_for_you = message.mentioned() || !tg.store.muted(&chat);
    if fresh && calls_for_you && !tg.on_screen(&chat) && !message.silent() {
        let (_, text) = sync::summary(message);
        tg.notify(&chat, message, text).await;
    }
}

async fn on_edit(tg: &Arc<Tg>, message: &Message) {
    let chat = chat_id(message.peer_id());
    let id = message.id().to_string();
    let mut changed = reactions_of(tg, &chat, &message.raw);
    changed |= super::buttons::refresh(tg, &chat, &id, &message.raw);
    // (an edit without an edit date is Telegram filling something in: a link's preview)
    if message.edit_date().is_some() && !message.edit_hide() {
        let (_, text) = sync::summary(message);
        changed |= tg.store.edit_message(&chat, &id, &text).unwrap_or(false);
    }
    if changed {
        tg.announce_message(&chat, &id).await;
        tg.chat_changed(&chat).await;
    }
}

fn what_doing(action: &tl::enums::SendMessageAction) -> &'static str {
    use tl::enums::SendMessageAction as A;
    match action {
        A::SendMessageTypingAction => "typing",
        A::SendMessageRecordAudioAction | A::SendMessageRecordRoundAction => "recording",
        A::SendMessageCancelAction => "",
        _ => "",
    }
}

async fn on_raw(tg: &Arc<Tg>, update: tl::enums::Update) {
    use tl::enums::Update as U;
    match update {
        // (a folder changed in another app: fetched again when next asked)
        U::DialogFilter(_) | U::DialogFilters | U::DialogFilterOrder(_) => super::folders::forget(),
        // (pinned or unpinned, here or on another device: the shell asks for the pins again)
        U::PinnedMessages(pinned) => tg.chat_changed(&chat_id(PeerId::from(pinned.peer))).await,
        U::PinnedChannelMessages(pinned) => {
            tg.chat_changed(&chat_id(PeerId::channel_unchecked(pinned.channel_id)))
                .await
        }
        U::ReadHistoryInbox(read) => {
            read_here(
                tg,
                &chat_id(PeerId::from(read.peer)),
                read.still_unread_count,
            )
            .await;
        }
        U::ReadChannelInbox(read) => {
            read_here(
                tg,
                &chat_id(PeerId::channel_unchecked(read.channel_id)),
                read.still_unread_count,
            )
            .await;
        }
        U::ReadHistoryOutbox(read) => {
            read_there(tg, &chat_id(PeerId::from(read.peer)), read.max_id).await
        }
        U::ReadChannelOutbox(read) => {
            read_there(
                tg,
                &chat_id(PeerId::channel_unchecked(read.channel_id)),
                read.max_id,
            )
            .await;
        }
        U::UserTyping(typing) => {
            let who = chat_id(PeerId::user_unchecked(typing.user_id));
            tg.typing(&who, &who, what_doing(&typing.action)).await;
        }
        U::ChatUserTyping(typing) => {
            let chat = chat_id(PeerId::chat_unchecked(typing.chat_id));
            tg.typing(
                &chat,
                &chat_id(PeerId::from(typing.from_id)),
                what_doing(&typing.action),
            )
            .await;
        }
        U::ChannelUserTyping(typing) => {
            let chat = chat_id(PeerId::channel_unchecked(typing.channel_id));
            tg.typing(
                &chat,
                &chat_id(PeerId::from(typing.from_id)),
                what_doing(&typing.action),
            )
            .await;
        }
        U::MessageReactions(update) => on_reactions(tg, update).await,
        U::MessagePoll(update) => super::polls::on_update(tg, update).await,
        U::Story(update) => super::stories::on_story(tg, update.peer, update.story).await,
        U::ReadStories(update) => super::stories::on_read(tg, update.peer, update.max_id).await,
        U::NotifySettings(update) => {
            if let tl::enums::NotifyPeer::Peer(peer) = update.peer {
                let peer = PeerId::from(peer.peer);
                let (chat, group) = (chat_id(peer), sync::is_group(peer));
                let until = sync::muted_until(&update.notify_settings);
                let _ = tg
                    .store
                    .describe_chat(&chat, group, None, None, Some(until), None);
                tg.chat_changed(&chat).await;
            }
        }
        U::FolderPeers(update) => {
            for tl::enums::FolderPeer::Peer(folder) in update.folder_peers {
                let peer = PeerId::from(folder.peer);
                let chat = chat_id(peer);
                let _ = tg.store.describe_chat(
                    &chat,
                    sync::is_group(peer),
                    None,
                    None,
                    None,
                    Some(folder.folder_id == 1),
                );
                tg.chat_changed(&chat).await;
            }
        }
        U::DialogPinned(update) => {
            if let tl::enums::DialogPeer::Peer(peer) = update.peer {
                let peer = PeerId::from(peer.peer);
                let chat = chat_id(peer);
                let _ = tg.store.set_pinned(
                    &chat,
                    sync::is_group(peer),
                    if update.pinned { now() } else { 0 },
                );
                tg.chat_changed(&chat).await;
            }
        }
        U::DialogUnreadMark(update) => {
            if let tl::enums::DialogPeer::Peer(peer) = update.peer {
                let peer = PeerId::from(peer.peer);
                let chat = chat_id(peer);
                let _ = tg
                    .store
                    .set_marked(&chat, sync::is_group(peer), update.unread);
                tg.chat_changed(&chat).await;
            }
        }
        U::UserStatus(update) => {
            let chat = chat_id(PeerId::user_unchecked(update.user_id));
            if tg.on_screen(&chat) {
                let (online, last_seen) = super::presence(&update.status);
                if let Some(bus) = tg.bus.get() {
                    bus.presence(&chat, online, last_seen).await;
                }
            }
        }
        _ => {}
    }
}

/// Read here or on another device, up to where `unread` are left.
async fn read_here(tg: &Arc<Tg>, chat: &str, unread: i32) {
    if unread <= 0 {
        let _ = tg.store.set_read(chat);
        tg.notes.forget(chat).await;
    } else {
        let group = sync::peer_id(chat).is_some_and(sync::is_group);
        let _ = tg
            .store
            .describe_chat(chat, group, None, Some(unread as u32), None, None);
    }
    tg.chat_changed(chat).await;
}

/// They read ours up to `max_id`: those of ours turn read.
async fn read_there(tg: &Arc<Tg>, chat: &str, max_id: i32) {
    tg.set_read_outbox(chat, max_id);
    let Ok(messages) = tg.store.messages(chat, 0, 100) else {
        return;
    };
    for message in messages {
        if !message.me
            || message.status >= status::READ
            || message.id.parse::<i32>().map_or(true, |id| id > max_id)
        {
            continue;
        }
        if tg
            .store
            .set_status(chat, &message.id, status::READ)
            .unwrap_or(false)
            && let Some(bus) = tg.bus.get()
        {
            bus.status(chat, &message.id, status::READ).await;
        }
    }
}

/// The line a notification gets: who said it, in a group.
pub fn line(group: bool, who: &str, text: &str) -> String {
    let text = preview(text);
    match who.split_whitespace().next() {
        Some(first) if group => format!("{first}: {text}"),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::as_emoji;
    use crate::bus::unmarked_emoji;

    #[test]
    fn hearts_are_marked_as_emoji_and_unmarked_for_telegram() {
        assert_eq!(as_emoji("❤"), "❤\u{fe0f}");
        assert_eq!(as_emoji("❤\u{fe0f}"), "❤\u{fe0f}");
        assert_eq!(as_emoji("❤\u{200d}🔥"), "❤\u{fe0f}\u{200d}🔥");
        assert_eq!(as_emoji("👍"), "👍");
        assert_eq!(unmarked_emoji("❤\u{fe0f}"), "❤");
        assert_eq!(unmarked_emoji("❤\u{fe0f}\u{200d}🔥"), "❤\u{200d}🔥");
    }

    #[test]
    fn lines() {
        assert_eq!(
            super::line(true, "Alice Smith", "hi  there"),
            "Alice: hi there"
        );
        assert_eq!(super::line(false, "Alice Smith", "hi"), "hi");
        assert_eq!(super::line(true, "", "hi"), "hi");
    }
}
