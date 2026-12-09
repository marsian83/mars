//! Messages pinned in a chat, and starred ones. Telegram's pins have no length (they stay
//! until unpinned) and a chat may hold many: they are asked of Telegram when shown, not
//! kept apart. Telegram has no starring: a star is kept here only.

use anyhow::{Result, bail};
use grammers_tl_types as tl;

use super::{Tg, sync};
use crate::store::preview;

/// The most pins shown for a chat (the latest ones).
const PINS_SHOWN: usize = 20;

/// Pins a message (`seconds` above 0: Telegram's pins don't run out), or (0) unpins it.
/// Quietly: the chat isn't notified. Telegram's own line for it ("… pinned a message")
/// comes as an update.
pub async fn pin(tg: &Tg, chat: &str, id: &str, seconds: u32) -> Result<()> {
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

/// The messages pinned in a chat, the newest message first (Telegram doesn't say when each
/// was pinned): (id, its line). Each is kept in the store too (not as new), so the chat can
/// be shown at it.
pub async fn list(tg: &Tg, chat: &str) -> Result<Vec<(String, String)>> {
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
            preview(&sync::summary(&message).1),
        ));
    }
    Ok(pins)
}

/// Stars a message, or unstars it: here only (Telegram has no starring).
pub async fn star(tg: &Tg, chat: &str, id: &str, starred: bool) -> Result<()> {
    if !tg.store.set_starred(chat, id, starred)? {
        bail!("no such message");
    }
    tg.announce_message(chat, id).await;
    Ok(())
}
