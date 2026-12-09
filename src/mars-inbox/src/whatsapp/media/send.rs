use crate::clock::unix_now;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow, bail};
use whatsapp_rust::download::MediaType;
use whatsapp_rust::media::{AudioOptions, DocumentOptions, ImageOptions, VideoOptions};
use whatsapp_rust::media::{audio_message, document_message, image_message, video_message};
use whatsapp_rust::prelude::*;
use whatsapp_rust::upload::UploadResponse;
use whatsapp_rust::waproto::codec;
use whatsapp_rust::{Client, UploadOptions};

use super::cache::poster_path;
use super::looked::{Looked, look_at, make_poster};
use crate::store::{Message, status};
use crate::whatsapp::{Wa, incoming, is_group, mentions, send_in};

const MAX_SEND_BYTES: u64 = 64 * 1024 * 1024;

struct Outgoing<'a> {
    kind: &'static str,
    mime: &'a str,
    caption: &'a str,
    name: &'a str,
    looked: &'a Looked,
}

fn kind_of(mime: &str) -> (&'static str, MediaType) {
    match mime {
        "image/jpeg" | "image/png" => ("image", MediaType::Image),
        "video/mp4" => ("video", MediaType::Video),
        "audio/ogg" | "audio/mpeg" | "audio/mp4" | "audio/wav" | "audio/flac" => {
            ("audio", MediaType::Audio)
        }
        _ => ("document", MediaType::Document),
    }
}

async fn read_checked(path: &str) -> Result<Vec<u8>> {
    let size = std::fs::metadata(path)
        .map_err(|e| anyhow!("{path}: {e}"))?
        .len();
    if size == 0 {
        bail!("that file is empty");
    }
    if size > MAX_SEND_BYTES {
        bail!("too big to send from here ({} MB)", size / (1024 * 1024));
    }
    let read = path.to_string();
    Ok(tokio::task::spawn_blocking(move || std::fs::read(read)).await??)
}

fn build_message(uploaded: UploadResponse, outgoing: &Outgoing<'_>) -> wa::Message {
    let (mime, caption, name, looked) = (
        outgoing.mime,
        outgoing.caption,
        outgoing.name,
        outgoing.looked,
    );
    match outgoing.kind {
        "image" => {
            let mut options = ImageOptions::default()
                .with_caption(caption)
                .with_mimetype(mime);
            if let Some(preview) = looked.preview.clone() {
                options = options.with_jpeg_thumbnail(preview);
            }
            image_message(uploaded, options)
        }
        "video" => {
            let mut options = VideoOptions::default()
                .with_caption(caption)
                .with_mimetype(mime);
            if let Some(preview) = looked.preview.clone() {
                options = options.with_jpeg_thumbnail(preview);
            }
            if looked.seconds > 0 {
                options = options.with_duration_seconds(looked.seconds);
            }
            video_message(uploaded, options)
        }
        "audio" => audio_message(uploaded, AudioOptions::default().with_mimetype(mime)),
        _ => document_message(
            uploaded,
            DocumentOptions::default()
                .with_file_name(name)
                .with_title(name)
                .with_caption(caption)
                .with_mimetype(mime),
        ),
    }
}

fn set_shape_and_drop_sidecars(message: &mut wa::Message, looked: &Looked) {
    if let Some(image) = message.image_message.as_option_mut()
        && looked.width > 0
    {
        (image.width, image.height) = (Some(looked.width), Some(looked.height));
    }
    if let Some(video) = message.video_message.as_option_mut()
        && looked.width > 0
    {
        (video.width, video.height) = (Some(looked.width), Some(looked.height));
    }
    if let Some(video) = message.video_message.as_option_mut() {
        video.streaming_sidecar = None;
    }
    if let Some(audio) = message.audio_message.as_option_mut() {
        audio.streaming_sidecar = None;
    }
}

pub(in crate::whatsapp) async fn file_message(
    client: &Client,
    path: &str,
    caption: &str,
) -> Result<(wa::Message, &'static str, String)> {
    let bytes = read_checked(path).await?;
    let name = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file")
        .to_string();
    let mime = crate::mime::mime_of(&name, &bytes);
    let (kind, media_type) = kind_of(mime);
    let looked = if matches!(kind, "image" | "video") {
        let at = path.to_string();
        tokio::task::spawn_blocking(move || look_at(&at))
            .await
            .unwrap_or_default()
    } else {
        Looked::default()
    };
    let uploaded = client
        .upload(bytes, media_type, UploadOptions::default())
        .await
        .map_err(|e| anyhow!("upload: {e}"))?;
    let outgoing = Outgoing {
        kind,
        mime,
        caption,
        name: &name,
        looked: &looked,
    };
    let mut message = build_message(uploaded, &outgoing);
    set_shape_and_drop_sidecars(&mut message, &looked);
    Ok((message, kind, name))
}

pub(in crate::whatsapp) async fn send_file(
    wa: &Wa,
    chat: &str,
    path: &str,
    caption: &str,
) -> Result<String> {
    let to: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    let client = wa.client()?;
    let (mut message, kind, name) = file_message(client, path, caption).await?;
    mentions::mark(client, &to, &mut message, caption).await;
    let sent = send_in(wa, client, chat, to, message.clone()).await?;
    let id = sent.message_id.to_string();
    let text = incoming::summary(&message).map_or_else(|| name.clone(), |(_, text)| text);
    let raw = codec::message_to_vec(&message);
    let stored = Message {
        chat,
        id: &id,
        sender: "",
        sender_name: "",
        from_me: true,
        ts: unix_now(),
        kind,
        text: &text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    wa.store.add_message(stored, is_group(chat), true)?;
    wa.store.set_media(chat, &id, path)?;
    if kind == "video" {
        make_poster(PathBuf::from(path), poster_path(wa, chat, &id)).await;
    }
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &id)) {
        bus.message(chat, shown).await;
    }
    wa.notes.forget(chat).await;
    Ok(id)
}
