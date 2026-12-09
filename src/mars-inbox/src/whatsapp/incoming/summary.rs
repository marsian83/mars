use whatsapp_rust::prelude::*;

use crate::store::{labelled, preview};
use crate::whatsapp::polls;

pub(in crate::whatsapp) fn summary(message: &wa::Message) -> Option<(&'static str, String)> {
    if let Some(text) = message.text_content() {
        return Some(("text", text.to_string()));
    }
    let base = message.get_base_message();
    if message.is_view_once() {
        return Some(view_once(base));
    }
    media_summary(base)
        .or_else(|| shared_summary(base))
        .or_else(|| {
            polls::creation(message).map(|poll| ("poll", line("Poll", poll.name.as_deref())))
        })
}

fn line(what: &str, caption: Option<&str>) -> String {
    labelled(what, caption.unwrap_or_default())
}

fn view_once(base: &wa::Message) -> (&'static str, String) {
    let what = if base.video_message.is_set() {
        "video"
    } else if base.audio_message.is_set() {
        "voice message"
    } else {
        "photo"
    };
    ("once", format!("View-once {what}: open it on your phone"))
}

fn media_summary(base: &wa::Message) -> Option<(&'static str, String)> {
    if let Some(image) = base.image_message.as_option() {
        return Some(("image", line("Photo", image.caption.as_deref())));
    }
    if let Some(video) = base.video_message.as_option() {
        let what = if video.gif_playback == Some(true) {
            "GIF"
        } else {
            "Video"
        };
        return Some(("video", line(what, video.caption.as_deref())));
    }
    if let Some(audio) = base.audio_message.as_option() {
        return Some(if audio.ptt == Some(true) {
            ("voice", "Voice message".to_string())
        } else {
            ("audio", "Audio".to_string())
        });
    }
    if let Some(document) = base.document_message.as_option() {
        let caption = document
            .caption
            .as_deref()
            .filter(|caption| !caption.is_empty());
        return Some((
            "document",
            line("Document", caption.or(document.file_name.as_deref())),
        ));
    }
    base.sticker_message
        .as_option()
        .map(|_| ("sticker", "Sticker".to_string()))
}

fn shared_summary(base: &wa::Message) -> Option<(&'static str, String)> {
    if let Some(place) = base.location_message.as_option() {
        return Some((
            "location",
            line(
                "Location",
                place.name.as_deref().or(place.address.as_deref()),
            ),
        ));
    }
    if base.live_location_message.as_option().is_some() {
        return Some(("location", "Live location".to_string()));
    }
    if let Some(contact) = base.contact_message.as_option() {
        return Some(("contact", line("Contact", contact.display_name.as_deref())));
    }
    base.contacts_array_message
        .as_option()
        .map(|_| ("contact", "Contacts".to_string()))
}

pub(super) fn quoted(chat: &str, message: &wa::Message) -> (String, String) {
    let Some(context) = message.get_base_message().context_info() else {
        return Default::default();
    };
    let text = context
        .quoted_message
        .as_option()
        .and_then(summary)
        .map(|(_, text)| preview(&text))
        .unwrap_or_default();
    let elsewhere = context
        .remote_jid
        .as_deref()
        .is_some_and(|jid| !jid.is_empty() && jid != chat);
    let id = if elsewhere {
        String::new()
    } else {
        context.stanza_id.clone().unwrap_or_default()
    };
    (id, text)
}

fn has_media(kind: &str) -> bool {
    matches!(
        kind,
        "image" | "video" | "voice" | "audio" | "document" | "sticker"
    )
}

pub(super) fn keeps(kind: &str, message: &wa::Message) -> bool {
    has_media(kind)
        || matches!(kind, "location" | "contact" | "poll")
        || message
            .get_base_message()
            .extended_text_message
            .as_option()
            .is_some_and(|text| {
                text.title.as_deref().is_some_and(|title| !title.is_empty())
                    || text
                        .matched_text
                        .as_deref()
                        .is_some_and(|url| !url.is_empty())
            })
}

#[cfg(test)]
mod tests {
    use super::*;
    use whatsapp_rust::waproto::codec;

    #[test]
    fn summaries() {
        assert_eq!(
            summary(&wa::Message::text("hi")),
            Some(("text", "hi".to_string()))
        );
        assert_eq!(summary(&wa::Message::default()), None);
        let mut image = wa::message::ImageMessage::default();
        image.caption = Some("the hills".to_string());
        let mut photo = wa::Message::default();
        photo.image_message = MessageField::some(image);
        assert_eq!(
            summary(&photo),
            Some(("image", "Photo: the hills".to_string()))
        );
        let mut audio = wa::message::AudioMessage::default();
        audio.ptt = Some(true);
        let mut voice = wa::Message::default();
        voice.audio_message = MessageField::some(audio);
        assert_eq!(
            summary(&voice),
            Some(("voice", "Voice message".to_string()))
        );
        let again = codec::message_decode(&codec::message_to_vec(&photo)).unwrap();
        assert_eq!(
            summary(&again),
            Some(("image", "Photo: the hills".to_string()))
        );
        assert!(has_media("voice") && !has_media("text"));
    }
}
