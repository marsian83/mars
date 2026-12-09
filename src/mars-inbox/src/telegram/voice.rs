use crate::clock::unix_now;
use crate::lock::lock;
use std::path::Path;
use std::time::Duration;

use anyhow::{Result, bail};
use grammers_client::message::InputMessage;
use grammers_session::types::PeerKind;
use grammers_tl_types as tl;
use log::warn;

use super::{Tg, sync};
use crate::clock::rounded_secs;
use crate::voice::{Recording, waveform};

const BARS: usize = 100;
const SAY_AGAIN: Duration = Duration::from_secs(5);

pub(super) async fn start(tg: &Tg, chat: &str) -> Result<()> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let file = tg.media.join(format!("voice-{}.ogg", unix_now()));
    let recording = Recording::start(chat, file.clone())?;
    *lock(&tg.recording) = Some(recording);
    let client = client.clone();
    let Ok(tg) = tg.arc() else { return Ok(()) };
    tokio::spawn(async move {
        while lock(&tg.recording).as_ref().is_some_and(|r| r.file == file) {
            let action = client.action(peer);
            if let Err(e) = action
                .oneshot(tl::enums::SendMessageAction::SendMessageRecordAudioAction)
                .await
            {
                warn!("saying we're recording: {e}");
            }
            tokio::time::sleep(SAY_AGAIN).await;
        }
    });
    Ok(())
}

pub(super) async fn stop(tg: &Tg, send: bool) -> Result<String> {
    let Some(recording) = lock(&tg.recording).take() else {
        bail!("nothing is being recorded")
    };
    let (chat, file) = (recording.chat.clone(), recording.file.clone());
    if let (Ok(client), Ok(peer)) = (tg.client(), sync::peer_ref(tg, &chat).await) {
        client.action(peer).cancel().await.ok();
    }
    let Some(lasted) = recording.stop(send).await? else {
        return Ok(String::new());
    };
    let sent = Box::pin(send_voice(tg, &chat, &file, lasted)).await;
    if sent.is_err() {
        std::fs::remove_file(&file).ok();
    }
    sent
}

async fn send_voice(tg: &Tg, chat: &str, file: &Path, lasted: Duration) -> Result<String> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let read = file.to_path_buf();
    let (size, drawn) = tokio::task::spawn_blocking(move || {
        (
            std::fs::metadata(&read).map(|m| m.len()),
            waveform(&read, BARS),
        )
    })
    .await?;
    if size? == 0 {
        bail!("nothing was recorded: is there a microphone?");
    }
    let uploaded = client.upload_file(file).await?;
    let voice = tl::types::DocumentAttributeAudio {
        voice: true,
        duration: i32::try_from(rounded_secs(lasted.as_secs_f64()).max(1)).unwrap_or(i32::MAX),
        title: None,
        performer: None,
        waveform: drawn.map(|levels| pack(&fifths(&levels))),
    };
    let media = tl::types::InputMediaUploadedDocument {
        nosound_video: false,
        force_file: false,
        spoiler: false,
        file: uploaded.raw,
        thumb: None,
        mime_type: "audio/ogg".to_string(),
        attributes: vec![voice.into()],
        stickers: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    };
    let sent = client
        .send_message(
            peer,
            InputMessage::new()
                .media(media)
                .reply_to(tg.reply_in(chat, "")),
        )
        .await?;
    let id = sent.id().to_string();
    sync::keep(tg, &sent, true)?;
    tg.store.set_media(chat, &id, &file.to_string_lossy())?;
    tg.announce_message(chat, &id).await;
    tg.chat_changed(chat).await;
    tg.notes.forget(chat).await;
    Ok(id)
}

fn fifths(levels: &[u8]) -> Vec<u8> {
    levels
        .iter()
        .map(|&level| u8::try_from((u16::from(level.min(100)) * 31 + 50) / 100).unwrap_or(31))
        .collect()
}

fn pack(bars: &[u8]) -> Vec<u8> {
    let mut packed = vec![0u8; (bars.len() * 5).div_ceil(8)];
    for (i, &bar) in bars.iter().enumerate() {
        let (byte, shift) = (i * 5 / 8, i * 5 % 8);
        let bits = u16::from(bar & 31) << shift;
        let [low, high] = bits.to_le_bytes();
        packed[byte] |= low;
        if let Some(next) = packed.get_mut(byte + 1) {
            *next |= high;
        }
    }
    packed
}

pub(super) async fn played(tg: &Tg, chat: &str, id: &str) -> Result<()> {
    let Some(shown) = tg.store.message(chat, id)? else {
        return Ok(());
    };
    if shown.me {
        return Ok(());
    }
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let id = vec![sync::message_id(id)?];
    if peer.id.kind() == PeerKind::Channel {
        client
            .invoke(&tl::functions::channels::ReadMessageContents {
                channel: peer.into(),
                id,
            })
            .await?;
    } else {
        client
            .invoke(&tl::functions::messages::ReadMessageContents { id })
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpack(packed: &[u8], count: usize) -> Vec<u8> {
        (0..count)
            .map(|i| {
                let (byte, shift) = (i * 5 / 8, i * 5 % 8);
                let low = u16::from(packed[byte]);
                let high = u16::from(packed.get(byte + 1).copied().unwrap_or(0));
                (((high << 8 | low) >> shift) & 31) as u8
            })
            .collect()
    }

    #[test]
    fn packs_five_bits_a_bar() {
        assert_eq!(pack(&[]), Vec::<u8>::new());
        assert_eq!(pack(&[31]), vec![0x1f]);
        assert_eq!(pack(&[1, 1]), vec![0x21, 0x00]);
        assert_eq!(pack(&[0, 31]), vec![0xe0, 0x03]);
        let bars: Vec<u8> = (0..100)
            .map(|i| u8::try_from(i * 7 % 32).unwrap())
            .collect();
        let packed = pack(&bars);
        assert_eq!(packed.len(), 63);
        assert_eq!(unpack(&packed, 100), bars);
    }

    #[test]
    fn levels_become_fifths() {
        assert_eq!(fifths(&[0, 50, 100, 255]), vec![0, 16, 31, 31]);
    }
}
