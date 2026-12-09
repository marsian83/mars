use anyhow::Result;
use grammers_client::message::{InputMessage, Message};
use grammers_tl_types as tl;

use super::mention::mention;
use super::parse::parse;
use crate::telegram::stories::StoryReply;
use crate::telegram::{Tg, stories, sync};

pub(in crate::telegram) async fn send(
    tg: &Tg,
    chat: &str,
    text: &str,
    reply_to: &str,
    preview: bool,
) -> Result<String> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let (plain, mut entities) = parse(text);
    let plain = mention(tg, &plain, &mut entities).await;
    let mut sent = if let Some((poster, number)) = stories::answered(tg, chat, reply_to).await {
        let story_reply = StoryReply {
            to: peer,
            plain,
            entities: entities.clone(),
            poster,
            number,
            preview,
        };
        stories::reply(client, story_reply).await?
    } else {
        let message = InputMessage::new()
            .text(plain)
            .fmt_entities(entities.clone())
            .reply_to(tg.reply_in(chat, reply_to))
            .link_preview(preview);
        client.send_message(peer, message).await?
    };
    restore_entities(&mut sent, entities);
    Ok(tg.sent(&sent).await)
}

fn restore_entities(sent: &mut Message, entities: Vec<tl::enums::MessageEntity>) {
    if let tl::enums::Message::Message(raw) = &mut sent.raw
        && raw.entities.as_ref().is_none_or(Vec::is_empty)
        && !entities.is_empty()
    {
        raw.entities = Some(entities);
    }
}
