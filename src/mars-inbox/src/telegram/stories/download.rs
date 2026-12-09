use anyhow::{Result, anyhow};
use grammers_client::media::Media;
use grammers_tl_types::{self as tl, Serializable};
use log::warn;

use super::held::stored_item;
use super::listing::by_number;
use super::story::{kind_of, parse_id};
use crate::store::STATUS_CHAT;
use crate::telegram::Tg;
use crate::telegram::media::{self, Target};

pub(in crate::telegram) async fn fetch(tg: &Tg, id: &str) -> Result<String> {
    if let Some(held) = media::held_file(tg, STATUS_CHAT, id) {
        return Ok(held);
    }
    let (poster, number) = parse_id(id).ok_or_else(|| anyhow!("not a story: {id}"))?;
    let client = tg.client()?;
    let fresh = match by_number(tg, client, poster, vec![number]).await {
        Ok(found) => found.into_iter().find_map(|item| match item {
            tl::enums::StoryItem::Item(item) => Some(*item),
            _ => None,
        }),
        Err(e) => {
            warn!("asking for story {id} again: {e}");
            None
        }
    };
    if let Some(item) = &fresh {
        tg.store.set_raw(
            STATUS_CHAT,
            id,
            &tl::enums::StoryItem::from(item.clone()).to_bytes(),
        )?;
    }
    let item = fresh
        .or_else(|| stored_item(tg, id))
        .ok_or_else(|| anyhow!("no such story"))?;
    let kind = kind_of(&item.media).ok_or_else(|| anyhow!("the story has nothing to fetch"))?;
    let found =
        Media::from_raw(item.media).ok_or_else(|| anyhow!("the story has nothing to fetch"))?;
    media::save(
        tg,
        client,
        &found,
        kind,
        &Target {
            chat: STATUS_CHAT,
            id,
        },
    )
    .await
}
