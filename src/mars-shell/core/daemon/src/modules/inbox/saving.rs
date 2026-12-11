use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::chats::ChatKey;
use super::commands::arg_key;
use super::look::{self, text};
use super::thread::{FetchFor, Msg};
use super::{Ev, Reader};
use crate::mailbox::{CANCELED, Cmd, CmdError, Reply};
use crate::util::file_chooser::{self, AskingApp, PickArgs, PickMode};
use crate::util::send_if_listening;

const SAVE_KEY: &str = "inbox.save";
const SAVE_TITLE: &str = "Save a copy";
const WHEN_IN_NAMES: &str = "%Y-%m-%d at %H.%M.%S";

fn extension_of(kind: &str, mime: &str) -> Option<&'static str> {
    let by_mime = match mime {
        "image/jpeg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/webp" => Some("webp"),
        "image/gif" => Some("gif"),
        "video/mp4" => Some("mp4"),
        "video/webm" => Some("webm"),
        "video/x-matroska" => Some("mkv"),
        "video/quicktime" => Some("mov"),
        "audio/mpeg" => Some("mp3"),
        "audio/ogg" => Some("ogg"),
        "audio/mp4" => Some("m4a"),
        "application/pdf" => Some("pdf"),
        _ => None,
    };
    by_mime.or(match kind {
        "image" => Some("jpg"),
        "video" => Some("mp4"),
        "voice" => Some("ogg"),
        "sticker" => Some("webp"),
        _ => None,
    })
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "image" => "Photo",
        "video" => "Video",
        "voice" => "Voice message",
        "sticker" => "Sticker",
        "audio" => "Audio",
        _ => "File",
    }
}

#[must_use]
pub(super) fn suggested_name(message: &Msg, tz: &TimeZone) -> String {
    let title = text(message, "title").trim();
    if !title.is_empty() {
        return title.replace(['/', '\0'], "_");
    }
    let kind = text(message, "kind");
    let sent = message.get("ts").and_then(Value::as_i64).unwrap_or(0);
    let named = match look::local(sent, tz) {
        Some(when) => format!("{} {}", kind_label(kind), when.strftime(WHEN_IN_NAMES)),
        None => kind_label(kind).to_string(),
    };
    match extension_of(kind, text(message, "mime")) {
        Some(extension) => format!("{named}.{extension}"),
        None => named,
    }
}

fn save_pick(name: String) -> PickArgs {
    PickArgs {
        mode: PickMode::Save,
        app: AskingApp::inbox(),
        key: Some(SAVE_KEY.to_string()),
        title: Some(SAVE_TITLE.to_string()),
        name: Some(name),
        ..PickArgs::default()
    }
}

fn part_beside(to: &Path) -> PathBuf {
    let name = to
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_default();
    to.with_file_name(format!(".{name}.mars-part"))
}

async fn copied(from: &str, to: &Path) -> Result<(), CmdError> {
    let part = part_beside(to);
    let placed = match tokio::fs::copy(from, &part).await {
        Ok(_) => tokio::fs::rename(&part, to).await,
        Err(error) => Err(error),
    };
    let Err(error) = placed else {
        return Ok(());
    };
    if let Err(left) = tokio::fs::remove_file(&part).await {
        log::info!(
            "inbox: {} stays after a failed save: {left}",
            part.display()
        );
    }
    Err(CmdError::new(
        "failed",
        format!("couldn't save it: {error}"),
    ))
}

async fn saved_to(
    to: PathBuf,
    fetched: tokio::sync::oneshot::Receiver<Result<Value, CmdError>>,
) -> Result<Value, CmdError> {
    let answer = fetched
        .await
        .map_err(|_| CmdError::unavailable("the inbox went away".into()))??;
    let from = answer.get("path").and_then(Value::as_str).unwrap_or("");
    if from.is_empty() {
        return Err(CmdError::new("failed", "couldn't fetch it".into()));
    }
    copied(from, &to).await?;
    Ok(json!({"path": to.to_string_lossy()}))
}

impl Reader {
    pub(super) fn save_as(&mut self, cmd: Cmd) {
        let key = arg_key(&cmd);
        let id = super::commands::arg(&cmd, "message");
        let held = self.conversations.get(&key).and_then(|c| c.model.held(&id));
        let Some(name) = held.map(|message| suggested_name(message, &self.tz)) else {
            return cmd
                .reply
                .err(CmdError::not_found(format!("no message {id} on screen")));
        };
        let (fetch_reply, fetched) = Reply::local();
        let fetch = self.fetch(&cmd, FetchFor::Showing);
        self.send_request(fetch, fetch_reply);
        let (hub, tx) = (self.ctx.hub.clone(), self.tx.clone());
        self.ctx.spawn(async move {
            let picked = file_chooser::picked(&hub, &save_pick(name)).await;
            let answer = match picked.map(|answer| answer.paths.into_iter().next()) {
                Ok(Some(to)) => {
                    send_if_listening(&tx, Ev::SavePicked { key, id });
                    saved_to(to, fetched).await
                }
                Ok(None) => Ok(json!({"path": ""})),
                Err(error) if error.code == CANCELED => Ok(json!({"path": ""})),
                Err(error) => Err(error),
            };
            cmd.reply.send(answer);
        });
    }

    pub(super) fn save_picked(&mut self, key: &ChatKey, id: &str) {
        let marked = self
            .conversations
            .get_mut(key)
            .is_some_and(|conversation| conversation.model.saving(id));
        if marked {
            self.publish_conversation(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(fields: Value) -> Msg {
        match fields {
            Value::Object(map) => map,
            _ => Msg::default(),
        }
    }

    #[test]
    fn a_file_keeps_the_name_it_was_sent_with() {
        let sent = message(json!({"kind": "video", "title": "Show.S01E01.mkv", "ts": 0}));
        assert_eq!(suggested_name(&sent, &TimeZone::UTC), "Show.S01E01.mkv");
    }

    #[test]
    fn a_name_never_leaves_its_folder() {
        let sent = message(json!({"kind": "document", "title": "../a/b.pdf"}));
        assert_eq!(suggested_name(&sent, &TimeZone::UTC), ".._a_b.pdf");
    }

    #[test]
    fn a_nameless_photo_is_named_by_kind_and_when_it_came() {
        let sent = message(json!({"kind": "image", "ts": 1_764_331_402}));
        assert_eq!(
            suggested_name(&sent, &TimeZone::UTC),
            "Photo 2025-11-28 at 12.03.22.jpg"
        );
    }

    #[test]
    fn the_extension_follows_the_type_before_the_kind() {
        let sent = message(json!({"kind": "video", "mime": "video/webm", "ts": 0}));
        assert_eq!(
            suggested_name(&sent, &TimeZone::UTC),
            "Video 1970-01-01 at 00.00.00.webm"
        );
    }
}
