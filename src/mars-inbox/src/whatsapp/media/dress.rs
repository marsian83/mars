use std::path::Path;

use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;

use super::cache::{keep_thumb, poster_path};
use super::downloadable::{downloadable, sidecar_of};
use crate::store::Shown;
use crate::whatsapp::Wa;

const DRESSED_KINDS: [&str; 6] = ["image", "video", "sticker", "voice", "audio", "document"];

pub(in crate::whatsapp) fn dress(wa: &Wa, chat: &str, shown: &mut Shown) {
    if !shown.media.is_empty() && !Path::new(&shown.media).exists() {
        shown.media.clear();
    }
    if !DRESSED_KINDS.contains(&shown.kind.as_str()) {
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
    dress_facts(wa, chat, shown, &message);
    dress_preview(wa, chat, shown, &message);
}

fn dress_facts(wa: &Wa, chat: &str, shown: &mut Shown, message: &wa::Message) {
    let base = message.get_base_message();
    if let Some((_, _, size)) = downloadable(message) {
        shown.size = size;
    }
    shown.album = crate::whatsapp::incoming::album_of(message);
    if let Some(m) = base.audio_message.as_option() {
        shown.seconds = m.seconds.unwrap_or(0);
    }
    if let Some(m) = base.video_message.as_option() {
        shown.seconds = m.seconds.unwrap_or(0);
        shown.gif = m.gif_playback == Some(true);
        let poster = poster_path(wa, chat, &shown.id);
        if poster.exists() {
            shown.poster = poster.to_string_lossy().into_owned();
        }
    }
    if let Some(m) = base.sticker_message.as_option() {
        shown.animated = m.is_animated == Some(true);
    }
    shown.streams = sidecar_of(message).is_some();
}

fn dress_preview(wa: &Wa, chat: &str, shown: &mut Shown, message: &wa::Message) {
    let base = message.get_base_message();
    let (width, height, preview) = if let Some(m) = base.image_message.as_option() {
        (m.width, m.height, m.jpeg_thumbnail.as_deref())
    } else if let Some(m) = base.video_message.as_option() {
        (m.width, m.height, m.jpeg_thumbnail.as_deref())
    } else if let Some(m) = base.sticker_message.as_option() {
        (m.width, m.height, m.png_thumbnail.as_deref())
    } else {
        return;
    };
    shown.width = width.unwrap_or(0);
    shown.height = height.unwrap_or(0);
    if let Some(preview) = preview.filter(|p| !p.is_empty())
        && (shown.media.is_empty() || shown.kind == "video")
    {
        shown.thumb = keep_thumb(wa, chat, &shown.id, preview);
    }
}
