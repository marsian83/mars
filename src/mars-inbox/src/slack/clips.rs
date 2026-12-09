use crate::clock::unix_now;
use crate::lock::lock;
use std::fs;
use std::sync::Arc;

use anyhow::{Result, bail};

use super::{Sl, files, notes};
use crate::voice::Recording;

pub(super) type Recorded = (Recording, String, bool);

pub(super) fn start(sl: &Sl, chat: &str, parent: &str, in_chat: bool) -> Result<()> {
    if chat.is_empty() || chat.starts_with('~') {
        bail!("pick a chat to record for");
    }
    if let Some((old, _, _)) = lock(&sl.recording).take() {
        let file = old.file.clone();
        drop(old);
        fs::remove_file(file).ok();
    }
    let file = sl.media.join(format!("clip-{}.ogg", unix_now()));
    fs::create_dir_all(&sl.media)?;
    let recording = Recording::start(chat, file)?;
    *lock(&sl.recording) = Some((recording, parent.to_string(), in_chat));
    Ok(())
}

pub(super) async fn stop(sl: &Arc<Sl>, send: bool) -> Result<String> {
    let Some((recording, parent, in_chat)) = lock(&sl.recording).take() else {
        bail!("nothing is being recorded")
    };
    let (chat, file) = (recording.chat.clone(), recording.file.clone());
    if recording.stop(send).await?.is_none() {
        return Ok(String::new());
    }
    if fs::metadata(&file).map_or(0, |m| m.len()) == 0 {
        fs::remove_file(&file).ok();
        bail!("nothing was recorded: is there a microphone?");
    }
    let sent = files::send_clip(sl, &chat, &parent, in_chat, &file).await;
    fs::remove_file(&file).ok();
    if sent.is_ok() {
        sl.notes.forget(&notes::key(&chat, &parent)).await;
    }
    sent
}
