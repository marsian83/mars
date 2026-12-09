use crate::clock::unix_now;
use anyhow::{Result, anyhow};
use whatsapp_rust::prelude::*;
use whatsapp_rust::{MessageId, MessageRef, PinDuration};

use super::{Wa, is_group};
use crate::clock::whole_secs;
use crate::store::{Message, status};
use std::time::Duration;

pub(super) async fn tell(wa: &Wa, chat: &str, id: &str, ts: i64, text: &str) {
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
    wa.store.add_message(notice, is_group(chat), true).ok();
    if let Some(bus) = wa.bus() {
        if let Ok(Some(shown)) = wa.store.message(chat, id) {
            bus.message(chat, shown).await;
        }
        bus.chat_changed(chat).await;
    }
}

const DAY: Duration = Duration::from_hours(24);
pub(super) const WEEK: Duration = Duration::from_hours(7 * 24);
const MONTH: Duration = Duration::from_hours(30 * 24);

struct Target {
    chat: Jid,
    id: String,
    sender: Option<Jid>,
    from_me: bool,
}

impl Target {
    fn of(wa: &Wa, chat: &str, id: &str) -> Result<Self> {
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
        Ok(Self {
            chat: chat_jid,
            id: id.to_string(),
            sender,
            from_me: shown.me,
        })
    }

    fn reference(&self) -> Result<MessageRef<'_>> {
        MessageRef::new(
            &self.chat,
            MessageId::new(&self.id).map_err(|e| anyhow!("{e}"))?,
            self.sender.as_ref(),
            self.from_me,
        )
        .map_err(|e| anyhow!("{e}"))
    }
}

pub(super) async fn star(wa: &Wa, chat: &str, id: &str, starred: bool) -> Result<()> {
    let client = wa.client()?;
    let message = Target::of(wa, chat, id)?;
    let target = message.reference()?;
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

pub(super) async fn pin(wa: &Wa, chat: &str, id: &str, seconds: u32) -> Result<()> {
    let client = wa.client()?;
    let message = Target::of(wa, chat, id)?;
    let target = message.reference()?;
    let now = unix_now();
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
    let (duration, lasts) = pin_duration(seconds);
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

fn pin_duration(seconds: u32) -> (PinDuration, i64) {
    let asked = Duration::from_secs(u64::from(seconds));
    let (pinned, lasts) = if asked <= DAY {
        (PinDuration::Hours24, DAY)
    } else if asked <= WEEK {
        (PinDuration::Days7, WEEK)
    } else {
        (PinDuration::Days30, MONTH)
    };
    (pinned, whole_secs(lasts))
}
