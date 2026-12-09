use anyhow::{Result, bail};
use grammers_tl_types as tl;

use super::{Tg, summary, sync};
use crate::store::preview;

const PINS_SHOWN: usize = 20;

pub(super) async fn pin(tg: &Tg, chat: &str, id: &str, seconds: u32) -> Result<()> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let id = sync::message_id(id)?;
    if seconds > 0 {
        client.pin_message(peer, id).await?;
    } else {
        client.unpin_message(peer, id).await?;
    }
    tg.chat_changed(chat).await;
    Ok(())
}

pub(super) async fn list(tg: &Tg, chat: &str) -> Result<Vec<(String, String)>> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let mut found = client
        .search_messages(peer)
        .filter(tl::enums::MessagesFilter::InputMessagesFilterPinned)
        .limit(PINS_SHOWN);
    let mut pins = Vec::new();
    while let Some(message) = found.next().await? {
        sync::keep(tg, &message, false)?;
        pins.push((
            message.id().to_string(),
            preview(&summary::summary(&message).1),
        ));
    }
    Ok(pins)
}

pub(super) async fn star(tg: &Tg, chat: &str, id: &str, starred: bool) -> Result<()> {
    if !tg.store.set_starred(chat, id, starred)? {
        bail!("no such message");
    }
    tg.announce_message(chat, id).await;
    Ok(())
}
