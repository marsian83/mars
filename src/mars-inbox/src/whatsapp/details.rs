//! What a message shows besides its line, read from the kept message each time it is
//! shown: a link's preview, a place, a contact card, a document's name and pages.

use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;
use whatsapp_rust::waproto::whatsapp as wa;

use super::Wa;
use super::media::keep_thumb;
use crate::store::Shown;

pub fn dress(wa: &Wa, chat: &str, shown: &mut Shown) {
    if !matches!(
        shown.kind.as_str(),
        "text" | "location" | "contact" | "document"
    ) {
        return;
    }
    let Some(raw) = wa
        .store
        .raw(chat, &shown.id)
        .ok()
        .flatten()
        .and_then(|(raw, _)| raw)
    else {
        return;
    };
    let Ok(message) = codec::message_decode(&raw) else {
        return;
    };
    let base = message.get_base_message();
    let mut thumb: Option<&[u8]> = None;
    if let Some(text) = base.extended_text_message.as_option() {
        // a Status post's colour and typeface
        if let Some(argb) = text
            .background_argb
            .filter(|_| chat == crate::store::STATUS_CHAT)
        {
            shown.background = format!("#{:06x}", argb & 0x00FF_FFFF);
            shown.font = text.font.map_or(0, |font| font as u32);
        }
        // a preview only where the sender's app made one (a title); a bare link is just text
        let title = text.title.as_deref().unwrap_or("");
        if !title.is_empty() {
            shown.url = text.matched_text.clone().unwrap_or_default();
            shown.title = title.to_string();
            shown.description = text.description.clone().unwrap_or_default();
            thumb = text.jpeg_thumbnail.as_deref();
            // the big card's picture, as the poster (fetched once)
            if let Some((large, width, height)) = super::links::large(wa, chat, &shown.id, text) {
                shown.poster = large;
                (shown.width, shown.height) = (width, height);
            }
        }
    } else if let Some(place) = base.location_message.as_option() {
        shown.latitude = place.degrees_latitude.unwrap_or(0.0);
        shown.longitude = place.degrees_longitude.unwrap_or(0.0);
        shown.title = place.name.clone().unwrap_or_default();
        shown.description = place.address.clone().unwrap_or_default();
        shown.url = place
            .url
            .clone()
            .filter(|url| !url.is_empty())
            .unwrap_or_else(|| map_url(shown.latitude, shown.longitude));
        thumb = place.jpeg_thumbnail.as_deref();
    } else if let Some(place) = base.live_location_message.as_option() {
        shown.latitude = place.degrees_latitude.unwrap_or(0.0);
        shown.longitude = place.degrees_longitude.unwrap_or(0.0);
        shown.title = "Live location".to_string();
        shown.description = place.caption.clone().unwrap_or_default();
        shown.url = map_url(shown.latitude, shown.longitude);
        thumb = place.jpeg_thumbnail.as_deref();
    } else if let Some(contact) = base.contact_message.as_option() {
        shown.title = contact.display_name.clone().unwrap_or_default();
        shown.people = people(contact);
    } else if let Some(contacts) = base.contacts_array_message.as_option() {
        shown.title = contacts.display_name.clone().unwrap_or_default();
        shown.people = contacts.contacts.iter().flat_map(people).collect();
    } else if let Some(document) = base.document_message.as_option() {
        shown.title = document
            .file_name
            .clone()
            .or_else(|| document.title.clone())
            .unwrap_or_default();
        shown.mime = document.mimetype.clone().unwrap_or_default();
        shown.pages = document.page_count.unwrap_or(0);
        thumb = document.jpeg_thumbnail.as_deref();
    }
    for field in [&mut shown.title, &mut shown.description, &mut shown.url] {
        if field.contains('\0') {
            *field = field.replace('\0', ""); // (D-Bus strings can't hold them)
        }
    }
    if let Some(thumb) = thumb.filter(|t| !t.is_empty()) {
        shown.thumb = keep_thumb(wa, chat, &shown.id, thumb);
    }
}

/// Where a place opens: OpenStreetMap, at a street's zoom.
pub fn map_url(latitude: f64, longitude: f64) -> String {
    format!(
        "https://www.openstreetmap.org/?mlat={latitude:.6}&mlon={longitude:.6}#map=17/{latitude:.6}/{longitude:.6}"
    )
}

/// The people a contact card holds: "name\tnumber\twhatsapp id" for each number.
fn people(contact: &wa::message::ContactMessage) -> Vec<String> {
    let name = contact.display_name.clone().unwrap_or_default();
    let card = contact.vcard.as_deref().unwrap_or("");
    let card_name = field(card, "FN").unwrap_or_default();
    let name = if name.is_empty() { card_name } else { name };
    let mut out = Vec::new();
    for (number, waid) in numbers(card) {
        let id = waid
            .map(|digits| format!("{digits}@s.whatsapp.net"))
            .unwrap_or_default();
        out.push(format!("{name}\t{number}\t{id}"));
    }
    if out.is_empty() {
        out.push(format!("{name}\t\t"));
    }
    out
}

/// A vCard's lines, folded ones joined again (a line that starts with a space goes on the one before).
fn lines(card: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in card.split('\n').map(|l| l.trim_end_matches('\r')) {
        match (
            line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')),
            out.last_mut(),
        ) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => out.push(line.to_string()),
        }
    }
    out
}

/// The value of a vCard property ("FN"), its parameters and any group ("item1.") aside.
fn field(card: &str, name: &str) -> Option<String> {
    lines(card).into_iter().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        let key = key.split(';').next()?.rsplit('.').next()?;
        key.eq_ignore_ascii_case(name)
            .then(|| value.trim().replace("\\,", ",").replace("\\;", ";"))
    })
}

/// Each telephone number on the card, with the WhatsApp number it is (waid=) if it says.
fn numbers(card: &str) -> Vec<(String, Option<String>)> {
    lines(card)
        .into_iter()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            let mut parts = key.split(';');
            let name = parts.next()?.rsplit('.').next()?;
            if !name.eq_ignore_ascii_case("TEL") {
                return None;
            }
            let waid = parts
                .filter_map(|p| p.split_once('='))
                .find(|(k, _)| k.eq_ignore_ascii_case("waid"))
                .map(|(_, v)| v.to_string())
                .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()));
            Some((value.trim().to_string(), waid))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards() {
        let card = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:;Alice;;;\r\nFN:Alice\r\nitem1.TEL;waid=15555550102:+1 555555\r\n 0102\r\nitem1.X-ABLabel:Mobile\r\nTEL;type=HOME:+1 555 0103\r\nEND:VCARD";
        assert_eq!(field(card, "FN").as_deref(), Some("Alice"));
        assert_eq!(
            numbers(card),
            vec![
                ("+1 5555550102".to_string(), Some("15555550102".to_string())),
                ("+1 555 0103".to_string(), None)
            ]
        );
        let mut contact = wa::message::ContactMessage::default();
        contact.vcard = Some(card.to_string());
        assert_eq!(
            people(&contact)[0],
            "Alice\t+1 5555550102\t15555550102@s.whatsapp.net"
        );
    }

    #[test]
    fn maps() {
        assert!(
            map_url(12.5, 77.25)
                .starts_with("https://www.openstreetmap.org/?mlat=12.500000&mlon=77.250000")
        );
    }
}
