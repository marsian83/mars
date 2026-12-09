use anyhow::Result;
use log::warn;
use whatsapp_rust::UploadOptions;
use whatsapp_rust::download::{DownloadLimits, DownloadParams, MediaType};
use whatsapp_rust::prelude::*;

use super::{FETCH, Preview};
use crate::lock::lock;
use crate::store::Shown;
use crate::whatsapp::Wa;
use crate::whatsapp::media::{file_name, keep_thumb};

pub(crate) async fn attach(
    client: &Client,
    message: &mut wa::Message,
    preview: &Preview,
) -> Result<()> {
    let base_text = message.text_content().unwrap_or_default().to_string();
    let mut text = message
        .extended_text_message
        .as_option()
        .cloned()
        .unwrap_or_else(|| {
            let mut text = wa::message::ExtendedTextMessage::default();
            text.text = Some(base_text);
            text
        });
    text.matched_text = Some(preview.url.clone());
    text.title = Some(preview.title.clone());
    text.description = Some(preview.description.clone()).filter(|d| !d.is_empty());
    text.preview_type = Some(wa::message::extended_text_message::PreviewType::NONE);
    text.jpeg_thumbnail = preview.small.clone();
    if let Some((large, width, height)) = &preview.large {
        let upload = client.upload(
            large.clone(),
            MediaType::LinkThumbnail,
            UploadOptions::default(),
        );
        match tokio::time::timeout(FETCH * 2, upload)
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("timed out")))
        {
            Ok(up) => {
                text.thumbnail_direct_path = Some(up.direct_path);
                text.thumbnail_sha256 = Some(up.file_sha256.to_vec());
                text.thumbnail_enc_sha256 = Some(up.file_enc_sha256.to_vec());
                text.media_key = Some(up.media_key.to_vec());
                text.media_key_timestamp = Some(up.media_key_timestamp);
                text.thumbnail_width = Some(*width);
                text.thumbnail_height = Some(*height);
            }
            Err(e) => warn!("a link preview's picture: {e}"),
        }
    }
    message.conversation = None;
    message.extended_text_message = MessageField::some(text);
    Ok(())
}
pub(crate) fn large(
    wa: &Wa,
    chat: &str,
    id: &str,
    text: &wa::message::ExtendedTextMessage,
) -> Option<(String, u32, u32)> {
    let (Some(path), Some(key), Some(sha), Some(enc)) = (
        text.thumbnail_direct_path.clone(),
        text.media_key.clone(),
        text.thumbnail_sha256.clone(),
        text.thumbnail_enc_sha256.clone(),
    ) else {
        return None;
    };
    let size = (
        text.thumbnail_width.unwrap_or(0),
        text.thumbnail_height.unwrap_or(0),
    );
    let file = wa
        .media
        .join(file_name(chat))
        .join(format!("{}.link.jpg", file_name(id)));
    if file.exists() {
        return Some((file.to_string_lossy().into_owned(), size.0, size.1));
    }
    let key_of = file.to_string_lossy().into_owned();
    if !lock(&wa.previews.1).insert(key_of.clone()) {
        return None;
    }
    let (Ok(wa), chat, id) = (wa.arc(), chat.to_string(), id.to_string()) else {
        return None;
    };
    tokio::spawn(async move {
        let fetched = async {
            let client = wa.client()?;
            let params =
                DownloadParams::encrypted(path, &key, &sha, &enc, 0, MediaType::LinkThumbnail)
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
            let bytes = tokio::time::timeout(
                FETCH * 3,
                client.download(&params, DownloadLimits::default()),
            )
            .await
            .map_err(|_| anyhow::anyhow!("timed out"))?
            .map_err(|e| anyhow::anyhow!("{e}"))?;
            std::fs::create_dir_all(file.parent().unwrap_or(&wa.media)).ok();
            std::fs::write(&file, bytes)?;
            anyhow::Ok(())
        }
        .await;
        match fetched {
            Ok(()) => {
                if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(&chat, &id)) {
                    bus.message(&chat, shown).await;
                }
            }
            Err(e) => warn!("a link preview's large picture: {e}"),
        }
        lock(&wa.previews.1).remove(&key_of);
    });
    None
}
pub(crate) fn shown(wa: &Wa, preview: &Preview) -> Shown {
    let mut shown = Shown {
        kind: "text".to_string(),
        url: preview.url.clone(),
        title: preview.title.clone(),
        description: preview.description.clone(),
        ..Shown::default()
    };
    if let Some(small) = preview
        .large
        .as_ref()
        .map(|(l, _, _)| l.as_slice())
        .or(preview.small.as_deref())
    {
        shown.thumb = keep_thumb(
            wa,
            "previews",
            &format!("{:x}", fxhash(&preview.url)),
            small,
        );
    }
    shown
}

fn fxhash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}
