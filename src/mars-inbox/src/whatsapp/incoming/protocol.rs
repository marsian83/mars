use whatsapp_rust::prelude::*;
use whatsapp_rust::types::message::MessageSource;

use super::summary::summary;
use crate::store::Shown;
use crate::whatsapp::{Wa, actions, is_group};

pub(super) async fn on_protocol(
    wa: &Wa,
    chat: &str,
    source: &MessageSource,
    protocol: &wa::message::ProtocolMessage,
) {
    use wa::message::protocol_message::Type;
    if protocol.r#type == Some(Type::EPHEMERAL_SETTING) {
        wa.store
            .set_expiration(
                chat,
                is_group(chat),
                protocol.ephemeral_expiration.unwrap_or(0),
            )
            .ok();
        if let (Some(bus), Ok(Some(changed))) = (wa.bus(), wa.store.chat(chat)) {
            bus.chat_changed(&changed.id).await;
        }
        return;
    }
    let Some(target) = protocol.key.as_option().and_then(|key| key.id.as_deref()) else {
        return;
    };
    match protocol.r#type {
        Some(Type::REVOKE) => actions::revoked(wa, chat, target).await,
        Some(Type::MESSAGE_EDIT) => on_edit(wa, chat, source, target, protocol).await,
        _ => {}
    }
}

async fn on_edit(
    wa: &Wa,
    chat: &str,
    source: &MessageSource,
    target: &str,
    protocol: &wa::message::ProtocolMessage,
) {
    let Some((_, text)) = protocol.edited_message.as_option().and_then(summary) else {
        return;
    };
    let Ok(Some(was)) = wa.store.message(chat, target) else {
        return;
    };
    if was.kind == "deleted" || !same_sender(&was, source) {
        return;
    }
    if wa.store.edit_message(chat, target, &text).unwrap_or(false)
        && let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, target))
    {
        bus.message(chat, shown).await;
    }
}

fn same_sender(was: &Shown, source: &MessageSource) -> bool {
    if was.me || source.is_from_me {
        return was.me && source.is_from_me;
    }
    was.sender == source.sender.to_non_ad_string()
        || source
            .sender_alt
            .as_ref()
            .is_some_and(|alt| was.sender == alt.to_non_ad_string())
}
