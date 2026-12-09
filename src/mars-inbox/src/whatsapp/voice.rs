use crate::clock::unix_now;
use crate::lock::lock;
use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use whatsapp_rust::UploadOptions;
use whatsapp_rust::download::MediaType;
use whatsapp_rust::media::{AudioOptions, audio_message};
use whatsapp_rust::prelude::*;
use whatsapp_rust::waproto::codec;

use super::{Wa, is_group, presence};
use crate::store::{Message, status};
pub(super) use crate::voice::Recording;
use crate::voice::waveform;

const BARS: usize = 64;

pub(super) async fn start(wa: &Wa, chat: &str) -> Result<()> {
    wa.client()?;
    let file = wa.media.join(format!("voice-{}.ogg", unix_now()));
    let recording = Recording::start(chat, file)?;
    *lock(&wa.recording) = Some(recording);
    presence::typing(wa, chat, "recording").await.ok();
    Ok(())
}

pub(super) async fn stop(wa: &Wa, send: bool) -> Result<String> {
    let Some(recording) = lock(&wa.recording).take() else {
        bail!("nothing is being recorded")
    };
    let (chat, file) = (recording.chat.clone(), recording.file.clone());
    presence::typing(wa, &chat, "").await.ok();
    let Some(lasted) = recording.stop(send).await? else {
        return Ok(String::new());
    };
    let sent = send_voice(wa, &chat, &file, lasted).await;
    if sent.is_err() {
        fs::remove_file(&file).ok();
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
        tokio::task::spawn_blocking(move || (fs::read(&read), waveform(&read, BARS))).await?;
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
        .with_duration_seconds(u32::try_from(lasted.as_secs().max(1)).unwrap_or(u32::MAX));
    if let Some(drawn) = drawn {
        options = options.with_waveform(drawn);
    }
    let mut message = audio_message(uploaded, options);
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
        ts: unix_now(),
        kind: "voice",
        text: "Voice message",
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    wa.store.add_message(stored, is_group(chat), true)?;
    wa.store.set_media(chat, &id, &file.to_string_lossy())?;
    if let (Some(bus), Ok(Some(shown))) = (wa.bus(), wa.store.message(chat, &id)) {
        bus.message(chat, shown).await;
    }
    wa.notes.forget(chat).await;
    Ok(id)
}
