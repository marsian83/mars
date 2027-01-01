use grammers_client::media::{Document, Media};
use grammers_client::message::Message;
use grammers_session::types::PeerId;
use grammers_tl_types as tl;

use super::sync::document_attributes;
use crate::clock::rounded_secs;
use crate::store;

type Line = (&'static str, String);

pub(super) fn summary(message: &Message) -> Line {
    if let Some(action) = message.action() {
        return action_line(message, action, message.outgoing());
    }
    let text = super::format::text_of(message);
    match message.media() {
        Some(media) => media_line(media, text),
        None => ("text", text),
    }
}

fn media_line(media: Media, text: String) -> Line {
    let with = |what: &str| store::labelled(what, &text);
    match media {
        Media::Photo(_) => ("image", with("Photo")),
        Media::Sticker(sticker) => (
            "sticker",
            format!("{} Sticker", sticker.emoji()).trim().to_string(),
        ),
        Media::Document(document) => document_line(&document, &with),
        Media::Contact(contact) => {
            let name = format!("{} {}", contact.first_name(), contact.last_name());
            ("contact", with(name.trim()))
        }
        Media::Poll(poll) => {
            let question = match poll.question() {
                tl::enums::TextWithEntities::Entities(q) => q.text.clone(),
            };
            ("poll", format!("Poll: {question}"))
        }
        Media::Geo(_) | Media::GeoLive(_) => ("location", with("Location")),
        Media::Venue(venue) => ("location", with(venue.title())),
        Media::Dice(dice) => ("text", dice.emoji().to_string()),
        Media::WebPage(_) => ("text", text),
        _ => ("text", with("Message")),
    }
}

fn document_line(document: &Document, with: &impl Fn(&str) -> String) -> Line {
    let attributes = document_attributes(document);
    if let Some(audio) = attributes.iter().find_map(|a| match a {
        tl::enums::DocumentAttribute::Audio(audio) => Some(audio),
        _ => None,
    }) {
        return audio_line(document, audio, with);
    }
    let video = attributes.iter().find_map(|a| match a {
        tl::enums::DocumentAttribute::Video(video) => Some(video),
        _ => None,
    });
    let animated = attributes
        .iter()
        .any(|a| matches!(a, tl::enums::DocumentAttribute::Animated));
    match video {
        Some(_) if animated => ("video", with("GIF")),
        Some(video) if video.round_message => (
            "video",
            with(&format!("Video message{}", duration(Some(video.duration)))),
        ),
        Some(video) => (
            "video",
            with(&format!("Video{}", duration(Some(video.duration)))),
        ),
        None => (
            "document",
            with(document.name().filter(|n| !n.is_empty()).unwrap_or("File")),
        ),
    }
}

fn audio_line(
    document: &Document,
    audio: &tl::types::DocumentAttributeAudio,
    with: &impl Fn(&str) -> String,
) -> Line {
    if audio.voice {
        return (
            "voice",
            with(&format!(
                "Voice message{}",
                duration(Some(f64::from(audio.duration)))
            )),
        );
    }
    let title = match (audio.performer.as_deref(), audio.title.as_deref()) {
        (Some(who), Some(title)) => format!("{who} – {title}"),
        (None, Some(title)) => title.to_string(),
        _ => document.name().unwrap_or("Audio").to_string(),
    };
    ("audio", with(&title))
}

fn duration(seconds: Option<f64>) -> String {
    let s = rounded_secs(seconds.unwrap_or(0.0));
    if s == 0 {
        String::new()
    } else {
        format!(" ({}:{:02})", s / 60, s % 60)
    }
}

fn action_line(message: &Message, action: &tl::enums::MessageAction, ours: bool) -> Line {
    use tl::enums::MessageAction as A;
    let who = if ours {
        "You".to_string()
    } else {
        message
            .sender()
            .and_then(|s| s.name().map(str::to_string))
            .unwrap_or_else(|| "Someone".to_string())
    };
    if let A::PhoneCall(call) = action {
        return ("call", call_line(call, ours));
    }
    let by = message.sender_id().and_then(PeerId::bare_id);
    ("notice", notice(action, &who, by))
}

fn notice(action: &tl::enums::MessageAction, who: &str, by: Option<i64>) -> String {
    use tl::enums::MessageAction as A;
    match action {
        A::ChatCreate(c) => format!("{who} created the group “{}”", c.title),
        A::ChannelCreate(c) => format!("Channel “{}” created", c.title),
        A::ChatEditTitle(c) => format!("{who} renamed the group to “{}”", c.title),
        A::ChatEditPhoto(_) => format!("{who} changed the group photo"),
        A::ChatDeletePhoto => format!("{who} removed the group photo"),
        A::ChatAddUser(c) if by.is_some_and(|by| c.users == [by]) => format!("{who} joined"),
        A::ChatAddUser(_) => format!("{who} added someone"),
        A::ChatDeleteUser(c) if by == Some(c.user_id) => format!("{who} left"),
        A::ChatDeleteUser(_) => format!("{who} removed someone"),
        A::ChatJoinedByLink(_) | A::ChatJoinedByRequest => format!("{who} joined"),
        A::PinMessage => format!("{who} pinned a message"),
        A::HistoryClear => "History cleared".to_string(),
        A::ScreenshotTaken => format!("{who} took a screenshot"),
        A::ContactSignUp => format!("{who} joined Telegram"),
        A::SetMessagesTtl(t) if t.period == 0 => format!("{who} turned off auto-delete"),
        A::SetMessagesTtl(_) => format!("{who} turned on auto-delete"),
        A::GroupCall(_) => "Voice chat".to_string(),
        _ => "Something changed in the chat".to_string(),
    }
}

fn call_line(call: &tl::types::MessageActionPhoneCall, ours: bool) -> String {
    let missed = matches!(call.reason, Some(tl::enums::PhoneCallDiscardReason::Missed));
    let kind = if call.video { "Video call" } else { "Call" };
    let line = if missed {
        format!("Missed {}", kind.to_lowercase())
    } else if ours {
        format!("Outgoing {}", kind.to_lowercase())
    } else {
        format!("Incoming {}", kind.to_lowercase())
    };
    format!("{line}{}", duration(call.duration.map(f64::from)))
}

#[cfg(test)]
mod tests {
    use grammers_tl_types as tl;

    use super::notice;

    const ALICE: i64 = 1;
    const BOB: i64 = 2;

    fn added(users: &[i64]) -> tl::enums::MessageAction {
        tl::types::MessageActionChatAddUser {
            users: users.to_vec(),
        }
        .into()
    }

    #[test]
    fn a_member_who_went_left_or_was_removed() {
        let gone = |user_id| -> tl::enums::MessageAction {
            tl::types::MessageActionChatDeleteUser { user_id }.into()
        };
        assert_eq!(notice(&gone(ALICE), "Alice", Some(ALICE)), "Alice left");
        assert_eq!(
            notice(&gone(BOB), "Alice", Some(ALICE)),
            "Alice removed someone"
        );
        assert_eq!(
            notice(&gone(BOB), "You", Some(ALICE)),
            "You removed someone"
        );
        assert_eq!(
            notice(&gone(BOB), "Someone", None),
            "Someone removed someone"
        );
    }

    #[test]
    fn a_member_who_came_joined_or_was_added() {
        assert_eq!(
            notice(&added(&[ALICE]), "Alice", Some(ALICE)),
            "Alice joined"
        );
        assert_eq!(
            notice(&added(&[BOB]), "Alice", Some(ALICE)),
            "Alice added someone"
        );
        assert_eq!(
            notice(&added(&[ALICE, BOB]), "Alice", Some(ALICE)),
            "Alice added someone"
        );
    }
}
