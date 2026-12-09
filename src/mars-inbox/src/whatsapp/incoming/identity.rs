use whatsapp_rust::Client;
use whatsapp_rust::prelude::*;
use whatsapp_rust::types::message::MessageSource;

use crate::whatsapp::Wa;

pub(super) async fn chat_id(wa: &Wa, client: &Client, source: &MessageSource) -> String {
    let chat = wa.canon(client, &source.chat).await;
    if source.is_group {
        return chat;
    }
    let alt = if source.is_from_me {
        source.recipient_alt.as_ref()
    } else {
        source.sender_alt.as_ref()
    };
    match alt.map(Jid::to_non_ad) {
        Some(alt) if alt.is_lid() && !chat.ends_with("@lid") => {
            let lid = alt.to_string();
            wa.fold(&lid, source.chat.to_non_ad_string().parse().ok().as_ref());
            lid
        }
        Some(alt) => {
            wa.fold(&chat, Some(&alt));
            chat
        }
        None => chat,
    }
}

pub(super) fn sender_name(wa: &Wa, sender: &str, push_name: &str, group: bool) -> String {
    wa.store.name_of(sender, push_name, group)
}

pub(in crate::whatsapp) async fn know_number(wa: &Wa, client: &Client, lid: &str) {
    if !lid.ends_with("@lid") || wa.store.has_number(lid) {
        return;
    }
    if let Ok(jid) = lid.parse::<Jid>()
        && let Ok(Some(entry)) = client.get_lid_pn_entry(&jid).await
    {
        wa.store
            .set_alias(&Jid::pn(&*entry.phone_number).to_string(), lid)
            .ok();
    }
}
