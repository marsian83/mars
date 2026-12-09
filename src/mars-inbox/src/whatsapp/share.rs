use crate::clock::unix_now;
use anyhow::{Result, anyhow, bail};
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;

use super::{Wa, is_group, send_in};
use crate::bus::Place;
use crate::store::{Message, phone, status};

pub(super) fn vcard(name: &str, number_id: &str) -> String {
    let digits = number_id.split(['@', ':']).next().unwrap_or(number_id);
    let name = name.replace(['\r', '\n'], " ");
    let escaped = name
        .replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,");
    format!(
        "BEGIN:VCARD\nVERSION:3.0\nN:;{escaped};;;\nFN:{escaped}\nTEL;type=CELL;type=VOICE;waid={digits}:{}\nEND:VCARD",
        phone(number_id)
    )
}

pub(super) async fn contact(wa: &Wa, chat: &str, person: &str) -> Result<String> {
    let Some(number) = wa.store.number_of(person) else {
        bail!("their number isn't known here, so they can't be shared from here");
    };
    let name = wa.store.name_of(person, "", false);
    let mut card = wa::message::ContactMessage::default();
    card.display_name = Some(name.clone());
    card.vcard = Some(vcard(&name, &number));
    let mut message = wa::Message::default();
    message.contact_message = MessageField::some(card);
    sent(wa, chat, message, "contact", &format!("Contact: {name}")).await
}

pub(super) async fn place(wa: &Wa, chat: &str, at: &Place<'_>) -> Result<String> {
    let Place {
        latitude,
        longitude,
        name,
        address,
    } = *at;
    if !at.on_earth() {
        bail!("that isn't a place on Earth");
    }
    let mut place = wa::message::LocationMessage::default();
    place.degrees_latitude = Some(latitude);
    place.degrees_longitude = Some(longitude);
    place.name = Some(name.to_string()).filter(|n| !n.is_empty());
    place.address = Some(address.to_string()).filter(|a| !a.is_empty());
    let mut message = wa::Message::default();
    message.location_message = MessageField::some(place);
    let line = if name.is_empty() {
        "Location".to_string()
    } else {
        format!("Location: {name}")
    };
    sent(wa, chat, message, "location", &line).await
}

async fn sent(wa: &Wa, chat: &str, message: wa::Message, kind: &str, text: &str) -> Result<String> {
    let client = wa.client()?;
    let to: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    let raw = codec::message_to_vec(&message);
    let result = send_in(wa, client, chat, to, message).await?;
    let id = result.message_id.to_string();
    let kept = Message {
        chat,
        id: &id,
        sender: "",
        sender_name: "",
        from_me: true,
        ts: unix_now(),
        kind,
        text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    wa.store.add_message(kept, is_group(chat), true)?;
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &id)) {
        bus.message(chat, shown).await;
    }
    wa.notes.forget(chat).await;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vcard_carries_the_name_and_whatsapp_number() {
        let card = vcard("Alice; K", "15555550100@s.whatsapp.net");
        assert!(card.contains("FN:Alice\\; K"));
        assert!(card.contains("waid=15555550100:+15555550100"));
        assert!(card.starts_with("BEGIN:VCARD") && card.ends_with("END:VCARD"));
    }
}
