use anyhow::Result;
use grammers_session::types::{PeerId, PeerKind};
use grammers_tl_types as tl;

use crate::bus::reactors_by_emoji;

use super::Tg;
use super::incoming;
use super::sync::{self, chat_id};

const LISTED_AT_MOST: i32 = 100;
const REFRESHED_AT_MOST: u32 = 50;
const DELETED: &str = "Deleted Account";

/// Who answered a message with each emoji, newest first ("You" for you). A channel keeps its
/// readers' reactions to itself: there, nobody. Telegram calls a message without reactions
/// (or deleted) an invalid one: what is held of its reactions is out of date, so asked again.
pub async fn reactors(tg: &Tg, chat: &str, message: &str) -> Result<Vec<(String, Vec<String>)>> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let asked = tl::functions::messages::GetMessageReactionsList {
        peer: peer.into(),
        id: sync::message_id(message)?,
        reaction: None,
        offset: None,
        limit: LISTED_AT_MOST,
    };
    let tl::enums::messages::MessageReactionsList::List(list) = match client.invoke(&asked).await {
        Ok(list) => list,
        Err(e) if e.is("BROADCAST_FORBIDDEN") => return Ok(Vec::new()),
        Err(e) if e.is("MSG_ID_INVALID") => {
            refresh(tg, chat, vec![sync::message_id(message)?]).await?;
            return Ok(Vec::new());
        }
        Err(e) => return Err(e.into()),
    };
    let names = sync::remember_peers(tg, client, list.users, list.chats).await;
    let pairs =
        list.reactions
            .iter()
            .filter_map(|tl::enums::MessagePeerReaction::Reaction(reaction)| {
                let emoji = incoming::emoji_of(&reaction.reaction)?;
                let name = if reaction.my {
                    "You".to_string()
                } else {
                    names
                        .get(&chat_id(PeerId::from(reaction.peer_id.clone())))
                        .cloned()
                        .unwrap_or_else(|| DELETED.to_string())
                };
                Some((emoji, name))
            });
    Ok(reactors_by_emoji(pairs))
}

/// A supergroup's or channel's reactions aren't told as they change, only asked for: as
/// Telegram's own apps do, its newest messages' are asked again each time it comes on screen.
pub async fn refresh_newest(tg: &Tg, chat: &str) -> Result<()> {
    if !sync::peer_id(chat).is_some_and(|peer| peer.kind() == PeerKind::Channel) {
        return Ok(());
    }
    let messages: Vec<i32> = tg
        .store
        .newest_ids(chat, REFRESHED_AT_MOST)?
        .iter()
        .filter_map(|id| id.parse().ok())
        .collect();
    if messages.is_empty() {
        return Ok(());
    }
    refresh(tg, chat, messages).await
}

async fn refresh(tg: &Tg, chat: &str, messages: Vec<i32>) -> Result<()> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let asked = tl::functions::messages::GetMessagesReactions {
        peer: peer.into(),
        id: messages,
    };
    let updates = match client.invoke(&asked).await? {
        tl::enums::Updates::Updates(updates) => updates.updates,
        tl::enums::Updates::Combined(updates) => updates.updates,
        tl::enums::Updates::UpdateShort(short) => vec![short.update],
        _ => Vec::new(),
    };
    for update in updates {
        if let tl::enums::Update::MessageReactions(update) = update {
            incoming::on_reactions(tg, update).await;
        }
    }
    Ok(())
}
