//! Voice messages of our own: recorded from the microphone (see crate::voice), sent as
//! WhatsApp plays them (Opus in Ogg, with its bars).

use std::path::Path;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use whatsapp_rust::UploadOptions;
use whatsapp_rust::download::MediaType;
use whatsapp_rust::media::{AudioOptions, audio_message};
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;

use super::{Wa, is_group, now_secs, presence};
use crate::store::{Message, status};
pub(super) use crate::voice::Recording;
use crate::voice::waveform;

/// The bars WhatsApp draws for a voice message.
const BARS: usize = 64;

pub async fn start(wa: &Wa, chat: &str) -> Result<()> {
    wa.client()?;
    let file = wa.media.join(format!("voice-{}.ogg", now_secs()));
    let recording = Recording::start(chat, file)?;
    // One at a time: a recording still open is dropped for the new one.
    *wa.recording.lock().unwrap() = Some(recording);
    let _ = presence::typing(wa, chat, "recording").await;
    Ok(())
}

/// Ends the recording; sends it, or drops it. The new message's id, empty when dropped.
pub async fn stop(wa: &Wa, send: bool) -> Result<String> {
    let Some(recording) = wa.recording.lock().unwrap().take() else {
        bail!("nothing is being recorded")
    };
    let (chat, file) = (recording.chat.clone(), recording.file.clone());
    let _ = presence::typing(wa, &chat, "").await;
    let Some(lasted) = recording.stop(send).await? else {
        return Ok(String::new());
    };
    let sent = send_voice(wa, &chat, &file, lasted).await;
    if sent.is_err() {
        let _ = std::fs::remove_file(&file);
    }
    sent
}

async fn send_voice(wa: &Wa, chat: &str, file: &Path, lasted: Duration) -> Result<String> {
    let to: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    let client = wa.client()?;
    let read = file.to_path_buf();
    let (bytes, drawn) =
        tokio::task::spawn_blocking(move || (std::fs::read(&read), waveform(&read, BARS))).await?;
    let bytes = bytes?;
    if bytes.is_empty() {
        bail!("nothing was recorded: is there a microphone?");
    }
    let uploaded = client
        .upload(bytes, MediaType::Audio, UploadOptions::default())
        .await
        .map_err(|e| anyhow!("upload: {e}"))?;
    let mut options = AudioOptions::default()
        .with_mimetype("audio/ogg; codecs=opus")
        .with_ptt(true)
        .with_duration_seconds(lasted.as_secs().max(1) as u32);
    if let Some(drawn) = drawn {
        options = options.with_waveform(drawn);
    }
    let mut message = audio_message(uploaded, options);
    // (no "streaming sidecar": whatsapp-rust lays it out unlike WhatsApp; see media::send_file)
    if let Some(audio) = message.audio_message.as_option_mut() {
        audio.streaming_sidecar = None;
    }
    let raw = codec::message_to_vec(&message);
    let sent = super::send_in(wa, client, chat, to, message).await?;
    let id = sent.message_id.to_string();
    let stored = Message {
        chat,
        id: &id,
        sender: "",
        sender_name: "",
        from_me: true,
        ts: now_secs(),
        kind: "voice",
        text: "Voice message",
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    wa.store.add_message(&stored, is_group(chat), true)?;
    wa.store.set_media(chat, &id, &file.to_string_lossy())?;
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &id)) {
        bus.message(chat, shown).await;
    }
    wa.notes.forget(chat).await;
    Ok(id)
}
