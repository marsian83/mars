use whatsapp_rust::download::Downloadable;
use whatsapp_rust::prelude::*;

use crate::whatsapp::stream;

pub(in crate::whatsapp) const AUTO_FETCH_BYTES: u64 = 3 * 1024 * 1024;

fn extension(mime: Option<&str>, fallback: &str) -> String {
    let mime = mime.unwrap_or("").split(';').next().unwrap_or("");
    match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "video/mp4" => "mp4",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/mp4" | "audio/aac" => "m4a",
        "application/pdf" => "pdf",
        _ => fallback,
    }
    .to_string()
}

fn document_extension(message: &wa::message::DocumentMessage) -> String {
    let named = message
        .file_name
        .as_deref()
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, end)| end);
    match named {
        Some(end)
            if !end.is_empty()
                && end.len() <= 5
                && end.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            end.to_ascii_lowercase()
        }
        _ => extension(message.mimetype.as_deref(), "bin"),
    }
}

pub(super) fn downloadable(message: &wa::Message) -> Option<(&dyn Downloadable, String, u64)> {
    let base = message.get_base_message();
    if let Some(m) = base.image_message.as_option() {
        return Some((
            m,
            extension(m.mimetype.as_deref(), "jpg"),
            m.file_length.unwrap_or(0),
        ));
    }
    if let Some(m) = base.sticker_message.as_option() {
        return Some((
            m,
            extension(m.mimetype.as_deref(), "webp"),
            m.file_length.unwrap_or(0),
        ));
    }
    if let Some(m) = base.video_message.as_option() {
        return Some((
            m,
            extension(m.mimetype.as_deref(), "mp4"),
            m.file_length.unwrap_or(0),
        ));
    }
    if let Some(m) = base.audio_message.as_option() {
        return Some((
            m,
            extension(m.mimetype.as_deref(), "ogg"),
            m.file_length.unwrap_or(0),
        ));
    }
    let m = base.document_message.as_option()?;
    Some((m, document_extension(m), m.file_length.unwrap_or(0)))
}

pub(in crate::whatsapp) fn fetch_unasked(message: &wa::Message) -> bool {
    let base = message.get_base_message();
    let gif = base
        .video_message
        .as_option()
        .is_some_and(|video| video.gif_playback == Some(true));
    (base.image_message.as_option().is_some() || base.sticker_message.as_option().is_some() || gif)
        && downloadable(message).is_some_and(|(_, _, size)| size > 0 && size <= AUTO_FETCH_BYTES)
}

pub(super) fn sidecar_of(message: &wa::Message) -> Option<stream::Sidecar> {
    let base = message.get_base_message();
    let (part, tags): (&dyn Downloadable, Option<&[u8]>) =
        if let Some(m) = base.video_message.as_option() {
            (m, m.streaming_sidecar.as_deref())
        } else {
            let m = base.audio_message.as_option()?;
            (m, m.streaming_sidecar.as_deref())
        };
    stream::Sidecar::new(part.media_key()?, part.app_info(), tags?)
}

macro_rules! each_media {
    ($message:expr, $m:ident => $body:expr) => {{
        let base: &mut wa::Message = $message;
        if let Some($m) = base.image_message.as_option_mut() {
            $body
        }
        if let Some($m) = base.video_message.as_option_mut() {
            $body
        }
        if let Some($m) = base.audio_message.as_option_mut() {
            $body
        }
        if let Some($m) = base.document_message.as_option_mut() {
            $body
        }
        if let Some($m) = base.sticker_message.as_option_mut() {
            $body
        }
    }};
}

pub(super) fn media_key(message: &wa::Message) -> Option<Vec<u8>> {
    let base = message.get_base_message();
    base.image_message
        .as_option()
        .and_then(|m| m.media_key.clone())
        .or_else(|| {
            base.video_message
                .as_option()
                .and_then(|m| m.media_key.clone())
        })
        .or_else(|| {
            base.audio_message
                .as_option()
                .and_then(|m| m.media_key.clone())
        })
        .or_else(|| {
            base.document_message
                .as_option()
                .and_then(|m| m.media_key.clone())
        })
        .or_else(|| {
            base.sticker_message
                .as_option()
                .and_then(|m| m.media_key.clone())
        })
}

pub(super) fn set_direct_path(message: &mut wa::Message, path: &str) {
    let base = base_mut(message);
    each_media!(&mut *base, m => { m.direct_path = Some(path.to_string()); m.url = None; });
}

fn base_mut(message: &mut wa::Message) -> &mut wa::Message {
    macro_rules! into {
        ($current:ident, $field:ident) => {
            if $current
                .$field
                .as_option()
                .is_some_and(|w| w.message.as_option().is_some())
            {
                $current = $current
                    .$field
                    .as_option_mut()
                    .unwrap()
                    .message
                    .as_option_mut()
                    .unwrap();
            }
        };
    }
    let mut current = message;
    into!(current, device_sent_message);
    into!(current, ephemeral_message);
    into!(current, view_once_message);
    into!(current, view_once_message_v2);
    into!(current, view_once_message_v2_extension);
    into!(current, document_with_caption_message);
    into!(current, edited_message);
    current
}
