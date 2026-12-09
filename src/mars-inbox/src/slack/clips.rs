//! Clips of our own: recorded from the microphone (crate::voice) and sent as Slack's audio
//! clips (files::send_clip), into a chat or among a message's replies.

use std::sync::Arc;

use anyhow::{Result, bail};

use super::{Sl, files, notes};
use crate::voice::Recording;

/// A recording under way, and where it goes: (the recording, its parent, also to the chat).
pub type Recorded = (Recording, String, bool);

/// Starts recording a clip for `chat` (among `parent`'s replies when it isn't "").
pub fn start(sl: &Sl, chat: &str, parent: &str, in_chat: bool) -> Result<()> {
    if chat.is_empty() || chat.starts_with('~') {
        bail!("pick a chat to record for");
    }
    if let Some((old, _, _)) = sl.recording.lock().unwrap().take() {
        let file = old.file.clone();
        drop(old);
        let _ = std::fs::remove_file(file);
    }
    let file = sl.media.join(format!("clip-{}.ogg", super::now()));
    std::fs::create_dir_all(&sl.media)?;
    let recording = Recording::start(chat, file)?;
    *sl.recording.lock().unwrap() = Some((recording, parent.to_string(), in_chat));
    Ok(())
}

/// Ends the recording; sends it, or drops it. The new message's id, empty when dropped.
pub async fn stop(sl: &Arc<Sl>, send: bool) -> Result<String> {
    let Some((recording, parent, in_chat)) = sl.recording.lock().unwrap().take() else {
        bail!("nothing is being recorded")
    };
    let (chat, file) = (recording.chat.clone(), recording.file.clone());
    if recording.stop(send).await?.is_none() {
        return Ok(String::new());
    }
    if std::fs::metadata(&file).map_or(0, |m| m.len()) == 0 {
        let _ = std::fs::remove_file(&file);
        bail!("nothing was recorded: is there a microphone?");
    }
    let sent = files::send_clip(sl, &chat, &parent, in_chat, &file).await;
    let _ = std::fs::remove_file(&file);
    if sent.is_ok() {
        sl.notes.forget(&notes::key(&chat, &parent)).await;
    }
    sent
}
