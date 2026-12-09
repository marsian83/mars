use std::sync::Arc;

use grammers_session::types::PeerId;
use grammers_tl_types as tl;
use log::warn;

use super::download::fetch;
use super::held::{gone, keep};
use super::listing::by_number;
use super::story::{shape, story_id};
use crate::store::{self, STATUS_CHAT};
use crate::telegram::{Tg, sync};

fn poster_name(tg: &Tg, poster: &str) -> String {
    tg.store.group_name(poster).unwrap_or_else(|| {
        let known = tg.store.name_of(poster, "", false);
        if known == store::fallback_name(poster) {
            String::new()
        } else {
            known
        }
    })
}

pub(in crate::telegram) async fn on_story(
    tg: &Arc<Tg>,
    peer: tl::enums::Peer,
    item: tl::enums::StoryItem,
) {
    let poster = sync::chat_id(PeerId::from(peer));
    let items = match item {
        tl::enums::StoryItem::Deleted(deleted) => {
            return gone(tg, &story_id(&poster, deleted.id)).await;
        }
        tl::enums::StoryItem::Skipped(skipped) => match tg.client() {
            Ok(client) => by_number(tg, client, &poster, vec![skipped.id])
                .await
                .unwrap_or_else(|e| {
                    warn!("{poster}'s new story: {e}");
                    Vec::new()
                }),
            Err(_) => return,
        },
        whole @ tl::enums::StoryItem::Item(_) => vec![whole],
    };
    let name = poster_name(tg, &poster);
    for item in &items {
        let tl::enums::StoryItem::Item(whole) = item else {
            continue;
        };
        let Some(story) = shape(&poster, &tg.me(), 0, whole) else {
            continue;
        };
        if !keep(tg, &story, item, &name).unwrap_or(false) {
            continue;
        }
        tg.announce_message(STATUS_CHAT, &story.id).await;
        if story.kind == "image" {
            let (tg, id) = (Arc::clone(tg), story.id.clone());
            tokio::spawn(async move {
                if let Err(e) = fetch(&tg, &id).await {
                    warn!("a story's photo: {e}");
                }
            });
        }
    }
}
