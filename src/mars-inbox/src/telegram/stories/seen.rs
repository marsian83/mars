use anyhow::{Result, anyhow};
use grammers_session::types::PeerId;
use grammers_tl_types as tl;

use super::held::held_ids;
use super::story::parse_id;
use crate::store::{STATUS_CHAT, status};
use crate::telegram::{Tg, sync};

pub(in crate::telegram) async fn on_read(tg: &Tg, peer: tl::enums::Peer, up_to: i32) {
    read_up_to(tg, &sync::chat_id(PeerId::from(peer)), up_to).await;
}

async fn read_up_to(tg: &Tg, poster: &str, up_to: i32) {
    for id in held_ids(tg) {
        let Some((of, number)) = parse_id(&id) else {
            continue;
        };
        if of == poster && number <= up_to && tg.store.set_seen(STATUS_CHAT, &id).unwrap_or(false) {
            tg.announce_message(STATUS_CHAT, &id).await;
        }
    }
}

pub(in crate::telegram) async fn view(tg: &Tg, id: &str) -> Result<()> {
    let post = tg
        .store
        .message(STATUS_CHAT, id)?
        .ok_or_else(|| anyhow!("no such story"))?;
    if post.me || post.status >= status::READ {
        return Ok(());
    }
    let (poster, number) = parse_id(id).ok_or_else(|| anyhow!("not a story: {id}"))?;
    let peer = sync::peer_ref(tg, poster).await?;
    tg.client()?
        .invoke(&tl::functions::stories::ReadStories {
            peer: peer.into(),
            max_id: number,
        })
        .await?;
    read_up_to(tg, poster, number).await;
    Ok(())
}
