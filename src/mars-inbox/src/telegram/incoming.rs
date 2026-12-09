use crate::clock::unix_now;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;

use grammers_client::message::Message;
use grammers_client::update::{MessageDeletion, Update};
use grammers_session::types::PeerId;
use grammers_tl_types as tl;
use log::warn;

use super::sync::{self, chat_id};
use super::{Tg, summary};
use crate::clock::whole_secs;
use crate::store::{ChatFacts, preview, status};

const STALE_AFTER: Duration = Duration::from_mins(10);
pub(super) const TYPING_FOR: Duration = Duration::from_secs(6);
const MAX_STAND_INS: i32 = 99;
const EMOJI_MARK: char = '\u{fe0f}';
const TEXT_STYLE_SYMBOLS: RangeInclusive<char> = '\u{2100}'..='\u{33ff}';
const RECENT_MESSAGES: u32 = 100;

pub(super) async fn on_update(tg: &Arc<Tg>, update: Update) {
    match update {
        Update::NewMessage(message) => on_message(tg, &message).await,
        Update::MessageEdited(message) => on_edit(tg, &message).await,
        Update::MessageDeleted(deletion) => on_deleted(tg, &deletion).await,
        Update::Raw(raw) => on_raw(tg, raw.raw).await,
        _ => {}
    }
}

async fn on_deleted(tg: &Tg, deletion: &MessageDeletion) {
    let ids: Vec<String> = deletion.messages().iter().map(i32::to_string).collect();
    for id in ids {
        let chats = match deletion.channel_id() {
            Some(channel) => vec![chat_id(PeerId::channel_unchecked(channel))],
            None => tg.store.chats_with(&id, "-100").unwrap_or_default(),
        };
        for chat in chats {
            if tg.store.delete_message(&chat, &id).unwrap_or(false) {
                tg.deleted(&chat, &id).await;
            }
        }
    }
}

pub(super) fn reactions_of(tg: &Tg, chat: &str, raw: &tl::enums::Message) -> bool {
    let tl::enums::Message::Message(message) = raw else {
        return false;
    };
    let Some(tl::enums::MessageReactions::Reactions(reactions)) = &message.reactions else {
        return false;
    };
    set_reactions(tg, chat, &message.id.to_string(), reactions)
}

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

pub(super) fn as_emoji(emoticon: &str) -> String {
    let mut out = String::new();
    let mut chars = emoticon.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if TEXT_STYLE_SYMBOLS.contains(&c) && chars.peek() != Some(&EMOJI_MARK) {
            out.push(EMOJI_MARK);
        }
    }
    out
}

pub(super) fn emoji_of(reaction: &tl::enums::Reaction) -> Option<String> {
    match reaction {
        tl::enums::Reaction::Emoji(emoji) => Some(as_emoji(&emoji.emoticon)),
        tl::enums::Reaction::Paid => Some("⭐".to_string()),
        tl::enums::Reaction::CustomEmoji(_) => Some("❤️".to_string()),
        tl::enums::Reaction::Empty => None,
    }
}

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
        for i in 0..others.clamp(0, MAX_STAND_INS) {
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

async fn on_message(tg: &Tg, message: &Message) {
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
        tg.notes.forget(&chat).await;
        return;
    }
    if message.mentioned() {
        tg.store.set_mentioned(&chat).ok();
    }
    tg.chat_changed(&chat).await;
    let fresh = unix_now() - message.date().as_second() <= whole_secs(STALE_AFTER);
    let calls_for_you = message.mentioned() || !tg.store.muted(&chat);
    if fresh && calls_for_you && !tg.on_screen(&chat) && !message.silent() {
        let (_, text) = summary::summary(message);
        tg.notify(&chat, message, text).await;
    }
}

async fn on_edit(tg: &Tg, message: &Message) {
    let chat = chat_id(message.peer_id());
    let id = message.id().to_string();
    let mut changed = reactions_of(tg, &chat, &message.raw);
    changed |= super::buttons::refresh(tg, &chat, &id, &message.raw);
    if message.edit_date().is_some() && !message.edit_hide() {
        let (_, text) = summary::summary(message);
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
        _ => "",
    }
}

fn presence(status: &tl::enums::UserStatus) -> (bool, i64) {
    match status {
        tl::enums::UserStatus::Online(_) => (true, 0),
        tl::enums::UserStatus::Offline(offline) => (false, i64::from(offline.was_online)),
        _ => (false, 0),
    }
}

async fn on_raw(tg: &Arc<Tg>, update: tl::enums::Update) {
    use tl::enums::Update as U;
    match update {
        U::DialogFilter(_) | U::DialogFilters | U::DialogFilterOrder(_) => super::folders::forget(),
        U::PinnedMessages(pinned) => tg.chat_changed(&chat_id(PeerId::from(pinned.peer))).await,
        U::PinnedChannelMessages(pinned) => {
            tg.chat_changed(&chat_id(PeerId::channel_unchecked(pinned.channel_id)))
                .await;
        }
        U::ReadHistoryInbox(read) => on_read_inbox(tg, read).await,
        U::ReadChannelInbox(read) => on_read_channel_inbox(tg, read).await,
        U::ReadHistoryOutbox(read) => on_read_outbox(tg, read).await,
        U::ReadChannelOutbox(read) => on_read_channel_outbox(tg, read).await,
        U::UserTyping(typing) => on_user_typing(tg, typing).await,
        U::ChatUserTyping(typing) => on_chat_typing(tg, typing).await,
        U::ChannelUserTyping(typing) => on_channel_typing(tg, typing).await,
        U::MessageReactions(update) => on_reactions(tg, update).await,
        U::MessagePoll(update) => super::polls::on_update(tg, update).await,
        U::Story(update) => super::stories::on_story(tg, update.peer, update.story).await,
        U::ReadStories(update) => super::stories::on_read(tg, update.peer, update.max_id).await,
        U::NotifySettings(update) => on_notify_settings(tg, update).await,
        U::FolderPeers(update) => on_folder_peers(tg, update).await,
        U::DialogPinned(update) => on_dialog_pinned(tg, update).await,
        U::DialogUnreadMark(update) => on_dialog_unread_mark(tg, update).await,
        U::UserStatus(update) => {
            let chat = chat_id(PeerId::user_unchecked(update.user_id));
            if tg.on_screen(&chat) {
                let (online, last_seen) = presence(&update.status);
                if let Some(bus) = tg.bus.get() {
                    bus.presence(&chat, online, last_seen).await;
                }
            }
        }
        _ => {}
    }
}

async fn on_read_inbox(tg: &Tg, read: tl::types::UpdateReadHistoryInbox) {
    let chat = chat_id(PeerId::from(read.peer));
    read_here(tg, &chat, read.still_unread_count).await;
}

async fn on_read_channel_inbox(tg: &Tg, read: tl::types::UpdateReadChannelInbox) {
    let chat = chat_id(PeerId::channel_unchecked(read.channel_id));
    read_here(tg, &chat, read.still_unread_count).await;
}

async fn on_read_outbox(tg: &Tg, read: tl::types::UpdateReadHistoryOutbox) {
    read_there(tg, &chat_id(PeerId::from(read.peer)), read.max_id).await;
}

async fn on_read_channel_outbox(tg: &Tg, read: tl::types::UpdateReadChannelOutbox) {
    let chat = chat_id(PeerId::channel_unchecked(read.channel_id));
    read_there(tg, &chat, read.max_id).await;
}

async fn on_user_typing(tg: &Tg, typing: tl::types::UpdateUserTyping) {
    let who = chat_id(PeerId::user_unchecked(typing.user_id));
    tg.typing(&who, &who, what_doing(&typing.action)).await;
}

async fn on_chat_typing(tg: &Tg, typing: tl::types::UpdateChatUserTyping) {
    let chat = chat_id(PeerId::chat_unchecked(typing.chat_id));
    let who = chat_id(PeerId::from(typing.from_id));
    tg.typing(&chat, &who, what_doing(&typing.action)).await;
}

async fn on_channel_typing(tg: &Tg, typing: tl::types::UpdateChannelUserTyping) {
    let chat = chat_id(PeerId::channel_unchecked(typing.channel_id));
    let who = chat_id(PeerId::from(typing.from_id));
    tg.typing(&chat, &who, what_doing(&typing.action)).await;
}

async fn on_notify_settings(tg: &Tg, update: tl::types::UpdateNotifySettings) {
    if let tl::enums::NotifyPeer::Peer(peer) = update.peer {
        let peer = PeerId::from(peer.peer);
        let (chat, group) = (chat_id(peer), sync::is_group(peer));
        let until = sync::muted_until(&update.notify_settings);
        let facts = ChatFacts::muted_until(until);
        tg.store.describe_chat(&chat, group, facts).ok();
        tg.chat_changed(&chat).await;
    }
}

async fn on_folder_peers(tg: &Tg, update: tl::types::UpdateFolderPeers) {
    for tl::enums::FolderPeer::Peer(folder) in update.folder_peers {
        let peer = PeerId::from(folder.peer);
        let chat = chat_id(peer);
        let facts = ChatFacts::archived(folder.folder_id == sync::ARCHIVE_FOLDER);
        tg.store
            .describe_chat(&chat, sync::is_group(peer), facts)
            .ok();
        tg.chat_changed(&chat).await;
    }
}

async fn on_dialog_pinned(tg: &Tg, update: tl::types::UpdateDialogPinned) {
    if let tl::enums::DialogPeer::Peer(peer) = update.peer {
        let peer = PeerId::from(peer.peer);
        let chat = chat_id(peer);
        let pinned_at = if update.pinned { unix_now() } else { 0 };
        tg.store
            .set_pinned(&chat, sync::is_group(peer), pinned_at)
            .ok();
        tg.chat_changed(&chat).await;
    }
}

async fn on_dialog_unread_mark(tg: &Tg, update: tl::types::UpdateDialogUnreadMark) {
    if let tl::enums::DialogPeer::Peer(peer) = update.peer {
        let peer = PeerId::from(peer.peer);
        let chat = chat_id(peer);
        tg.store
            .set_marked(&chat, sync::is_group(peer), update.unread)
            .ok();
        tg.chat_changed(&chat).await;
    }
}

async fn read_here(tg: &Tg, chat: &str, unread: i32) {
    if let Ok(unread) = u32::try_from(unread)
        && unread > 0
    {
        let group = sync::is_group_chat(chat);
        tg.store
            .describe_chat(chat, group, ChatFacts::unread(unread))
            .ok();
    } else {
        tg.store.set_read(chat).ok();
        tg.notes.forget(chat).await;
    }
    tg.chat_changed(chat).await;
}

async fn read_there(tg: &Tg, chat: &str, max_id: i32) {
    tg.set_read_outbox(chat, max_id);
    let Ok(messages) = tg.store.messages(chat, 0, RECENT_MESSAGES) else {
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

pub(super) fn line(group: bool, who: &str, text: &str) -> String {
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
    fn a_group_line_starts_with_the_first_name_of_the_sender() {
        assert_eq!(
            super::line(true, "Alice Smith", "hi  there"),
            "Alice: hi there"
        );
        assert_eq!(super::line(false, "Alice Smith", "hi"), "hi");
        assert_eq!(super::line(true, "", "hi"), "hi");
    }
}
