//! Messages pinned in a chat (WhatsApp keeps up to three, each for a day, a week or a
//! month): told by whoever pins one, kept with when it runs out, and pinned from here too.

use anyhow::{Result, anyhow};
use whatsapp_rust::prelude::*;
use whatsapp_rust::{MessageId, MessageRef, PinDuration};

use super::{Wa, is_group, now_secs};
use crate::store::{Message, status};

/// How long a pin lasts when it doesn't say (WhatsApp's default).
pub const DEFAULT_S: i64 = 7 * 86400;

/// A line in the chat saying so, and the chat told again (its pinned bar).
pub async fn tell(wa: &Wa, chat: &str, id: &str, ts: i64, text: &str) {
    let notice = Message {
        chat,
        id,
        sender: "",
        sender_name: "",
        from_me: true,
        ts,
        kind: "notice",
        text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: None,
    };
    let _ = wa.store.add_message(&notice, is_group(chat), true);
    if let Some(bus) = wa.bus() {
        if let Ok(Some(shown)) = wa.store.message(chat, id) {
            bus.message(chat, shown).await;
        }
        bus.chat_changed(chat).await;
    }
}

/// Stars a message, or unstars it (WhatsApp keeps that with the account: the phone follows).
pub async fn star(wa: &Wa, chat: &str, id: &str, starred: bool) -> Result<()> {
    let client = wa.client()?;
    let chat_jid: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    let shown = wa
        .store
        .message(chat, id)?
        .ok_or_else(|| anyhow!("no such message"))?;
    let sender: Option<Jid> = if shown.me {
        None
    } else {
        shown.sender.parse().ok()
    };
    let target = MessageRef::new(
        &chat_jid,
        MessageId::new(id).map_err(|e| anyhow!("{e}"))?,
        sender.as_ref(),
        shown.me,
    )
    .map_err(|e| anyhow!("{e}"))?;
    if starred {
        client
            .chat_actions()
            .star_message(&target)
            .await
            .map_err(|e| anyhow!("{e}"))?;
    } else {
        client
            .chat_actions()
            .unstar_message(&target)
            .await
            .map_err(|e| anyhow!("{e}"))?;
    }
    if wa.store.set_starred(chat, id, starred)?
        && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, id))
    {
        bus.message(chat, shown).await;
    }
    Ok(())
}

/// Pins a message for `seconds` (a day, a week or 30 days), or (0) unpins it.
pub async fn pin(wa: &Wa, chat: &str, id: &str, seconds: u32) -> Result<()> {
    let client = wa.client()?;
    let chat_jid: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    let shown = wa
        .store
        .message(chat, id)?
        .ok_or_else(|| anyhow!("no such message"))?;
    let sender: Option<Jid> = if shown.me {
        None
    } else {
        shown.sender.parse().ok()
    };
    let target = MessageRef::new(
        &chat_jid,
        MessageId::new(id).map_err(|e| anyhow!("{e}"))?,
        sender.as_ref(),
        shown.me,
    )
    .map_err(|e| anyhow!("{e}"))?;
    let now = now_secs();
    if seconds == 0 {
        client
            .unpin_message(&target)
            .await
            .map_err(|e| anyhow!("{e}"))?;
        wa.store.set_pin(chat, id, 0, now)?;
        tell(
            wa,
            chat,
            &super::info::notice_id("unpin"),
            now,
            "You unpinned a message",
        )
        .await;
        return Ok(());
    }
    let duration = match seconds {
        s if s <= 86400 => PinDuration::Hours24,
        s if s <= 7 * 86400 => PinDuration::Days7,
        _ => PinDuration::Days30,
    };
    let lasts = match duration {
        PinDuration::Hours24 => 86400,
        PinDuration::Days7 => 7 * 86400,
        _ => 30 * 86400,
    };
    client
        .pin_message(&target, duration)
        .await
        .map_err(|e| anyhow!("{e}"))?;
    wa.store.set_pin(chat, id, now + lasts, now)?;
    tell(
        wa,
        chat,
        &super::info::notice_id("pin"),
        now,
        "You pinned a message",
    )
    .await;
    Ok(())
}
