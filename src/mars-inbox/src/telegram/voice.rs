//! Voice messages: ours recorded from the microphone (see crate::voice) and sent as
//! Telegram plays them (Opus in Ogg, with its bars), and theirs told as played.

use std::path::Path;
use std::time::Duration;

use anyhow::{Result, bail};
use grammers_client::message::InputMessage;
use grammers_session::types::PeerKind;
use grammers_tl_types as tl;
use log::warn;

use super::{Tg, sync};
use crate::voice::{Recording, waveform};

/// The bars Telegram draws for a voice message.
const BARS: usize = 100;
/// Telegram forgets "recording" after a few seconds unless it is said again.
const SAY_AGAIN: Duration = Duration::from_secs(5);

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub async fn start(tg: &Tg, chat: &str) -> Result<()> {
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let file = tg.media.join(format!("voice-{}.ogg", now_secs()));
    let recording = Recording::start(chat, file.clone())?;
    // One at a time: a recording still open is dropped for the new one.
    *tg.recording.lock().unwrap() = Some(recording);
    // "recording…" in the chat for as long as this one lasts
    let client = client.clone();
    let Ok(tg) = tg.arc() else { return Ok(()) };
    tokio::spawn(async move {
        while tg
            .recording
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|r| r.file == file)
        {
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

/// Ends the recording; sends it, or drops it. The new message's id, empty when dropped.
pub async fn stop(tg: &Tg, send: bool) -> Result<String> {
    let Some(recording) = tg.recording.lock().unwrap().take() else {
        bail!("nothing is being recorded")
    };
    let (chat, file) = (recording.chat.clone(), recording.file.clone());
    if let (Ok(client), Ok(peer)) = (tg.client(), sync::peer_ref(tg, &chat).await) {
        let _ = client.action(peer).cancel().await;
    }
    let Some(lasted) = recording.stop(send).await? else {
        return Ok(String::new());
    };
    let sent = send_voice(tg, &chat, &file, lasted).await;
    if sent.is_err() {
        let _ = std::fs::remove_file(&file);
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
        duration: lasted.as_secs_f64().round().max(1.0) as i32,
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
    // kept with its file (ours already: nothing to fetch), then shown
    sync::keep(tg, &sent, true)?;
    tg.store.set_media(chat, &id, &file.to_string_lossy())?;
    tg.announce_message(chat, &id).await;
    tg.chat_changed(chat).await;
    tg.notes.forget(chat).await;
    Ok(id)
}

/// Levels 0..=100 as Telegram's 0..=31.
fn fifths(levels: &[u8]) -> Vec<u8> {
    levels
        .iter()
        .map(|&level| ((u16::from(level.min(100)) * 31 + 50) / 100) as u8)
        .collect()
}

/// Telegram's waveform: each bar (0..=31) in 5 bits, one after another from the lowest bit
/// of the first byte up.
fn pack(bars: &[u8]) -> Vec<u8> {
    let mut packed = vec![0u8; (bars.len() * 5).div_ceil(8)];
    for (i, &bar) in bars.iter().enumerate() {
        let (byte, shift) = (i * 5 / 8, i * 5 % 8);
        let bits = u16::from(bar & 31) << shift;
        packed[byte] |= bits as u8;
        if let Some(next) = packed.get_mut(byte + 1) {
            *next |= (bits >> 8) as u8;
        }
    }
    packed
}

/// A voice message of theirs was played here: Telegram tells them (its dot goes).
pub async fn played(tg: &Tg, chat: &str, id: &str) -> Result<()> {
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

    /// Telegram's own reading of a waveform, to check the packing against.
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
        // the second bar straddles the first two bytes
        assert_eq!(pack(&[0, 31]), vec![0xe0, 0x03]);
        // a whole message's worth: 100 bars in 63 bytes, read back as written
        let bars: Vec<u8> = (0..100).map(|i| (i * 7 % 32) as u8).collect();
        let packed = pack(&bars);
        assert_eq!(packed.len(), 63);
        assert_eq!(unpack(&packed, 100), bars);
    }

    #[test]
    fn levels_become_fifths() {
        assert_eq!(fifths(&[0, 50, 100, 255]), vec![0, 16, 31, 31]);
    }
}
