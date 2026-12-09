use std::sync::Arc;

use anyhow::Result;
use whatsapp_rust::waproto::codec;

use super::{Wa, incoming};
use crate::bus::Bus;

pub(super) fn prepare(wa: &Wa) -> Result<()> {
    crate::audio::clear_left_behind(&wa.account.id);
    for chat in wa.store.chats_ending("@newsletter")? {
        wa.store.delete_chat(&chat)?;
    }
    retitle_view_once(wa)
}

fn retitle_view_once(wa: &Wa) -> Result<()> {
    if wa.store.meta("once").is_some() {
        return Ok(());
    }
    for (chat, id, raw) in wa.store.unfetched()? {
        if let Ok(message) = codec::message_decode(&raw)
            && let Some(("once", text)) = incoming::summary(&message)
        {
            wa.store.retitle(&chat, &id, "once", &text)?;
        }
    }
    wa.store.set_meta("once", "1")?;
    Ok(())
}

pub(super) async fn start_bus(wa: &Arc<Wa>) -> Result<()> {
    let backend = Arc::clone(wa);
    let bus = Bus::start(&wa.account.service, Arc::clone(&wa.store), backend).await?;
    wa.bus.set(bus).ok();
    if let (Some(bus), Some(account)) = (wa.bus(), wa.store.meta("account")) {
        bus.set_account(&account).await;
    }
    Ok(())
}
