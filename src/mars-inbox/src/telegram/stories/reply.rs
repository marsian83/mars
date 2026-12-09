use anyhow::{Result, anyhow};
use grammers_client::Client;
use grammers_client::message::{InputMessage, Message};
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types as tl;

use super::posting::{random_id, updates_in};
use super::story::{parse_id, story_id};
use crate::store::{STATUS_CHAT, preview};
use crate::telegram::{Tg, sync};

pub(in crate::telegram) struct StoryReply {
    pub(in crate::telegram) to: PeerRef,
    pub(in crate::telegram) plain: String,
    pub(in crate::telegram) entities: Vec<tl::enums::MessageEntity>,
    pub(in crate::telegram) poster: PeerRef,
    pub(in crate::telegram) number: i32,
    pub(in crate::telegram) preview: bool,
}

impl StoryReply {
    fn request(&self, random_id: i64) -> tl::functions::messages::SendMessage {
        tl::functions::messages::SendMessage {
            no_webpage: !self.preview,
            silent: false,
            background: false,
            clear_draft: false,
            peer: self.to.into(),
            reply_to: Some(
                tl::types::InputReplyToStory {
                    peer: self.poster.into(),
                    story_id: self.number,
                }
                .into(),
            ),
            message: self.plain.clone(),
            random_id,
            reply_markup: None,
            entities: (!self.entities.is_empty()).then(|| self.entities.clone()),
            schedule_date: None,
            schedule_repeat_period: None,
            send_as: None,
            noforwards: false,
            update_stickersets_order: false,
            invert_media: false,
            quick_reply_shortcut: None,
            effect: None,
            allow_paid_floodskip: false,
            allow_paid_stars: None,
            suggested_post: None,
            rich_message: None,
        }
    }

    fn sent_short(self, client: &Client, short: tl::types::UpdateShortSentMessage) -> Message {
        let header = tl::types::MessageReplyStoryHeader {
            peer: self.poster.id.into(),
            story_id: self.number,
        };
        let mut sent = Message::from_raw_short_updates(
            client,
            short,
            InputMessage::new()
                .text(self.plain)
                .fmt_entities(self.entities),
            self.to,
        );
        if let tl::enums::Message::Message(raw) = &mut sent.raw {
            raw.reply_to = Some(header.into());
        }
        sent
    }

    async fn sent(
        self,
        client: &Client,
        answer: tl::enums::Updates,
        random_id: i64,
    ) -> Result<Message> {
        if let tl::enums::Updates::UpdateShortSentMessage(short) = answer {
            return Ok(self.sent_short(client, short));
        }
        let number = updates_in(&answer)
            .into_iter()
            .find_map(|update| match update {
                tl::enums::Update::MessageId(sent) if sent.random_id == random_id => Some(sent.id),
                _ => None,
            })
            .ok_or_else(|| anyhow!("Telegram didn't say which message it sent"))?;
        let found = client.get_messages_by_id(self.to, &[number]).await?;
        found
            .into_iter()
            .flatten()
            .next()
            .ok_or_else(|| anyhow!("the answer is gone"))
    }
}

pub(in crate::telegram) async fn answered(
    tg: &Tg,
    chat: &str,
    reply_to: &str,
) -> Option<(PeerRef, i32)> {
    let (poster, number) = parse_id(reply_to)?;
    if poster != chat {
        return None;
    }
    tg.store.message(STATUS_CHAT, reply_to).ok()??;
    Some((sync::peer_ref(tg, poster).await.ok()?, number))
}

fn quote_line(caption: &str) -> String {
    let said = preview(caption);
    if said.is_empty() {
        "Story".to_string()
    } else {
        format!("Story · {said}")
    }
}

pub(in crate::telegram) fn quoted(tg: &Tg, poster: PeerId, number: i32) -> String {
    let id = story_id(&sync::chat_id(poster), number);
    quote_line(
        &tg.store
            .message(STATUS_CHAT, &id)
            .ok()
            .flatten()
            .map(|held| held.text)
            .unwrap_or_default(),
    )
}

pub(in crate::telegram) async fn reply(
    client: &Client,
    story_reply: StoryReply,
) -> Result<Message> {
    let random_id = random_id();
    let answer = client.invoke(&story_reply.request(random_id)).await?;
    story_reply.sent(client, answer, random_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_quote_the_story() {
        assert_eq!(quote_line(""), "Story");
        assert_eq!(quote_line("At the lake"), "Story · At the lake");
    }
}
