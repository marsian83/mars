//! Forum topics: a big group split into threads, each with its own messages. A message
//! belongs to the topic its reply header names (the topic's id is the id of the message
//! that opened it); one with no header is in General (id 1). The shell shows the topics as
//! a row over the conversation and only the chosen one's messages; while one is chosen
//! (`viewing`), the history fetched and what's sent without a reply go to it.

use anyhow::Result;
use grammers_client::Client;
use grammers_tl_types as tl;

use super::Tg;
use super::sync::{self, peer_ref};

/// General: the topic every forum has, of messages that name no other.
pub const GENERAL: u32 = 1;

/// The topic a message of a forum is in.
pub fn topic_of(raw: &tl::enums::Message) -> u32 {
    let reply_to = match raw {
        tl::enums::Message::Message(m) => &m.reply_to,
        tl::enums::Message::Service(m) => {
            // (the message that opened a topic is its first, and its id is the topic's)
            if matches!(m.action, tl::enums::MessageAction::TopicCreate(_)) {
                return u32::try_from(m.id).unwrap_or(GENERAL);
            }
            &m.reply_to
        }
        tl::enums::Message::Empty(_) => return 0,
    };
    match reply_to {
        Some(tl::enums::MessageReplyHeader::Header(h)) if h.forum_topic => {
            u32::try_from(h.reply_to_top_id.or(h.reply_to_msg_id).unwrap_or(1)).unwrap_or(GENERAL)
        }
        _ => GENERAL,
    }
}

/// Fills in a message's topic, in a forum.
pub fn dress(tg: &Tg, chat: &str, shown: &mut crate::store::Shown) {
    if tg.store.kind(chat) != "forum" {
        return;
    }
    if let Some(raw) = tg
        .store
        .raw(chat, &shown.id)
        .ok()
        .flatten()
        .and_then(|(raw, _)| raw)
        && let Some(message) = sync::decode(&raw)
    {
        shown.topic = topic_of(&message);
    }
}

/// A forum's topics, General first, then as Telegram orders them (pinned, then the
/// latest active): (id, title, unread). Hidden and deleted ones are left out.
pub async fn list(tg: &Tg, client: &Client, chat: &str) -> Result<Vec<(u32, String, u32)>> {
    let peer = peer_ref(tg, chat).await?;
    let tl::enums::messages::ForumTopics::Topics(found) = client
        .invoke(&tl::functions::messages::GetForumTopics {
            peer: peer.into(),
            q: None,
            offset_date: 0,
            offset_id: 0,
            offset_topic: 0,
            limit: 100,
        })
        .await?;
    let mut out: Vec<(u32, String, u32)> = found
        .topics
        .into_iter()
        .filter_map(|topic| match topic {
            tl::enums::ForumTopic::Topic(t) if !t.hidden || t.id == GENERAL as i32 => Some((
                u32::try_from(t.id).ok()?,
                if t.title.is_empty() {
                    "General".to_string()
                } else {
                    t.title
                },
                u32::try_from(t.unread_count).unwrap_or(0),
            )),
            _ => None,
        })
        .collect();
    if let Some(at) = out.iter().position(|t| t.0 == GENERAL) {
        let general = out.remove(at);
        out.insert(0, general);
    }
    Ok(out)
}

/// A page of a topic's messages, older than `before` (0: the newest), into the store.
/// How many there were.
pub async fn page(
    tg: &Tg,
    client: &Client,
    chat: &str,
    topic: u32,
    before: i32,
    limit: i32,
) -> Result<usize> {
    let peer = peer_ref(tg, chat).await?;
    let found = client
        .invoke(&tl::functions::messages::GetReplies {
            peer: peer.into(),
            msg_id: topic as i32,
            offset_id: before,
            offset_date: 0,
            add_offset: 0,
            limit,
            max_id: 0,
            min_id: 0,
            hash: 0,
        })
        .await?;
    let raw = match found {
        tl::enums::messages::Messages::Messages(m) => m.messages,
        tl::enums::messages::Messages::Slice(m) => m.messages,
        tl::enums::messages::Messages::ChannelMessages(m) => m.messages,
        tl::enums::messages::Messages::NotModified(_) => Vec::new(),
    };
    let ids: Vec<i32> = raw
        .iter()
        .filter_map(|m| match m {
            tl::enums::Message::Message(m) => Some(m.id),
            tl::enums::Message::Service(m) => Some(m.id),
            tl::enums::Message::Empty(_) => None,
        })
        .collect();
    if ids.is_empty() {
        return Ok(0);
    }
    // (fetched again by id: that's how the library gives them whole, with their senders)
    let mut count = 0;
    for message in client
        .get_messages_by_id(peer, &ids)
        .await?
        .into_iter()
        .flatten()
    {
        sync::keep(tg, &message, false)?;
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(reply_to: Option<tl::types::MessageReplyHeader>) -> tl::enums::Message {
        let mut m = tl::types::Message {
            out: false,
            mentioned: false,
            media_unread: false,
            silent: false,
            post: false,
            from_scheduled: false,
            legacy: false,
            edit_hide: false,
            pinned: false,
            noforwards: false,
            invert_media: false,
            offline: false,
            video_processing_pending: false,
            paid_suggested_post_stars: false,
            paid_suggested_post_ton: false,
            id: 50,
            from_id: None,
            from_boosts_applied: None,
            from_rank: None,
            peer_id: tl::enums::Peer::Channel(tl::types::PeerChannel { channel_id: 7 }),
            saved_peer_id: None,
            fwd_from: None,
            via_bot_id: None,
            via_business_bot_id: None,
            reply_to: None,
            date: 0,
            message: String::new(),
            media: None,
            reply_markup: None,
            entities: None,
            views: None,
            forwards: None,
            replies: None,
            edit_date: None,
            post_author: None,
            grouped_id: None,
            reactions: None,
            restriction_reason: None,
            ttl_period: None,
            quick_reply_shortcut_id: None,
            effect: None,
            factcheck: None,
            report_delivery_until_date: None,
            paid_message_stars: None,
            suggested_post: None,
            schedule_repeat_period: None,
            summary_from_language: None,
            guestchat_via_from: None,
            rich_message: None,
        };
        m.reply_to = reply_to.map(tl::enums::MessageReplyHeader::Header);
        tl::enums::Message::Message(m)
    }

    fn header(
        forum_topic: bool,
        msg: Option<i32>,
        top: Option<i32>,
    ) -> tl::types::MessageReplyHeader {
        tl::types::MessageReplyHeader {
            reply_to_scheduled: false,
            forum_topic,
            quote: false,
            reply_to_ephemeral: false,
            reply_to_msg_id: msg,
            reply_to_peer_id: None,
            reply_from: None,
            reply_media: None,
            reply_to_top_id: top,
            quote_text: None,
            quote_entities: None,
            quote_offset: None,
            todo_item_id: None,
            poll_option: None,
            quote_rich: None,
        }
    }

    #[test]
    fn a_message_is_in_the_topic_its_header_names() {
        assert_eq!(topic_of(&message(None)), GENERAL);
        // straight into a topic: the header names the topic itself
        assert_eq!(topic_of(&message(Some(header(true, Some(12), None)))), 12);
        // a reply inside a topic: the topic is the top
        assert_eq!(
            topic_of(&message(Some(header(true, Some(40), Some(12))))),
            12
        );
        // a reply in General names no topic
        assert_eq!(
            topic_of(&message(Some(header(false, Some(40), None)))),
            GENERAL
        );
    }
}
