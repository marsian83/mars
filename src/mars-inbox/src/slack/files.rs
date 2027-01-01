use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};

use super::api::LARGEST_FILE_BYTES;
use super::{Sl, text};
use crate::file_name::{LONGEST_NAME_BYTES, shortened};
use crate::media_tool;
use crate::store::Shown;

const PROGRESS_STEP_BYTES: u64 = 256 * 1024;
const CLIP_NAME: &str = "audio_message.m4a";

pub(super) fn first_file(raw: &Value) -> Option<&Value> {
    raw.get("files")
        .and_then(Value::as_array)?
        .iter()
        .find(|f| {
            !matches!(
                f.get("mode").and_then(Value::as_str),
                Some("tombstone" | "hidden_by_limit")
            )
        })
}

pub(super) fn dress(raw: &Value, shown: &mut Shown) {
    let Some(file) = first_file(raw) else { return };
    let text = |key: &str| {
        file.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let number = |key: &str| file.get(key).and_then(Value::as_u64).unwrap_or(0);
    let small = |key: &str| u32::try_from(number(key)).unwrap_or(u32::MAX);
    shown.title = [text("title"), text("name")]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    shown.mime = text("mimetype");
    shown.size = number("size");
    shown.width = small("original_w");
    shown.height = small("original_h");
    shown.seconds = u32::try_from(number("duration_ms") / 1000).unwrap_or(u32::MAX);
    shown.clip = matches!(text("subtype").as_str(), "slack_audio" | "slack_video");
    shown.transcript = transcript(file);
}

pub(super) fn transcript(file: &Value) -> String {
    let Some(heard) = file.get("transcription") else {
        return String::new();
    };
    if let Some(words) = heard.as_str() {
        return words.trim().to_string();
    }
    ["/preview/content", "/content", "/text"]
        .iter()
        .find_map(|path| heard.pointer(path).and_then(Value::as_str))
        .unwrap_or_default()
        .trim()
        .to_string()
}

pub(super) async fn send_clip(
    sl: &Arc<Sl>,
    chat: &str,
    parent: &str,
    in_chat: bool,
    recording: &Path,
) -> Result<String> {
    let webm = recording.with_extension("webm");
    let (from, to) = (recording.to_path_buf(), webm.clone());
    let remuxed = tokio::task::spawn_blocking(move || {
        let mut remux = media_tool::ffmpeg();
        remux
            .args(["-loglevel", "error", "-i"])
            .arg(&from)
            .args(["-c:a", "copy", "-y"]);
        media_tool::output(&mut remux, &to);
        media_tool::run(remux, None, media_tool::CONVERT_FOR)
    })
    .await?
    .context("ffmpeg didn't start or took too long")?;
    if !remuxed.status.success() {
        std::fs::remove_file(&webm).ok();
        bail!("the recording couldn't be made ready for Slack");
    }
    let bytes = tokio::fs::read(&webm).await?;
    std::fs::remove_file(&webm).ok();
    let api = sl.api()?;
    let length = bytes.len().to_string();
    let asked = api
        .call(
            "files.getUploadURL",
            &[
                ("filename", CLIP_NAME),
                ("length", &length),
                ("subtype", "slack_audio"),
            ],
        )
        .await?;
    let text_of = |v: &Value, key: &str| {
        v.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let (url, id) = (text_of(&asked, "upload_url"), text_of(&asked, "file"));
    if url.is_empty() || id.is_empty() {
        bail!("Slack gave nowhere to upload to");
    }
    api.upload(&url, bytes).await?;
    let files = json!([{"id": id, "title": CLIP_NAME}]).to_string();
    api.call("files.completeUpload", &[("files", &files)])
        .await?;
    let mut form = vec![
        ("files", id.as_str()),
        ("channel", chat),
        ("broadcast", if in_chat { "true" } else { "false" }),
    ];
    if !parent.is_empty() {
        form.push(("thread_ts", parent));
    }
    let shared = api.call("files.share", &form).await?;
    Ok(text_of(&shared, "file_msg_ts"))
}

fn file_for(media: &Path, chat: &str, message: &str, name: &str) -> PathBuf {
    let safe: String = name
        .chars()
        .map(|c| if c == '/' || c.is_control() { '_' } else { c })
        .collect();
    let safe = if safe.trim().is_empty() || safe.starts_with('.') {
        format!("file{safe}")
    } else {
        safe
    };
    media.join(chat).join(shortened(
        &format!("{message}-{safe}"),
        LONGEST_NAME_BYTES - ".part".len(),
    ))
}

pub(super) async fn fetch(sl: &Arc<Sl>, chat: &str, message: &str) -> Result<String> {
    let (raw, media) = sl
        .store
        .raw(chat, message)?
        .ok_or_else(|| anyhow!("no such message"))?;
    if !media.is_empty() && Path::new(&media).exists() {
        return Ok(media);
    }
    let raw: Value = serde_json::from_slice(&raw.unwrap_or_default())?;
    let file = first_file(&raw).ok_or_else(|| anyhow!("this message has no file"))?;
    let url = ["url_private_download", "url_private"]
        .iter()
        .find_map(|key| file.get(*key).and_then(Value::as_str))
        .ok_or_else(|| anyhow!("Slack gave no address for this file"))?;
    let name = ["name", "title"]
        .iter()
        .find_map(|key| file.get(*key).and_then(Value::as_str))
        .unwrap_or("file");
    let to = file_for(&sl.media, chat, message, name);
    std::fs::create_dir_all(to.parent().unwrap_or(&sl.media))?;
    let (tell, mut told) = tokio::sync::mpsc::unbounded_channel::<(u64, u64)>();
    let forward = async {
        let mut last = 0;
        while let Some((done, total)) = told.recv().await {
            if done >= last + PROGRESS_STEP_BYTES || done == total {
                last = done;
                if let Some(bus) = sl.bus.get() {
                    bus.progress(chat, message, done, total).await;
                }
            }
        }
    };
    let api = sl.api()?;
    let download = api.download(url, &to, move |done, total| {
        tell.send((done, total)).is_ok()
    });
    let (fetched, ()) = tokio::join!(download, forward);
    if let Err(e) = fetched {
        if let Some(bus) = sl.bus.get() {
            bus.progress(chat, message, 0, 0).await;
        }
        return Err(e);
    }
    let path = to.to_string_lossy().into_owned();
    sl.store.set_media(chat, message, &path)?;
    sl.announce(chat, message).await;
    Ok(path)
}

pub(super) async fn send(
    sl: &Arc<Sl>,
    chat: &str,
    parent: &str,
    path: &str,
    caption: &str,
) -> Result<String> {
    let meta = tokio::fs::metadata(path)
        .await
        .with_context(|| format!("reading {path}"))?;
    if !meta.is_file() {
        bail!("{path} isn't a file");
    }
    let size = meta.len();
    if size > LARGEST_FILE_BYTES {
        bail!("Slack takes files up to 1 GB");
    }
    let file = std::fs::File::open(path).with_context(|| format!("reading {path}"))?;
    let name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_string();
    let api = sl.api()?;
    let length = size.to_string();
    let asked = api
        .call(
            "files.getUploadURLExternal",
            &[("filename", &name), ("length", &length)],
        )
        .await?;
    let text_of = |v: &Value, key: &str| {
        v.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let (url, id) = (text_of(&asked, "upload_url"), text_of(&asked, "file_id"));
    if url.is_empty() || id.is_empty() {
        bail!("Slack gave nowhere to upload to");
    }
    api.upload(&url, file).await?;
    let files = json!([{"id": id, "title": name}]).to_string();
    let mut form = vec![("files", files.as_str()), ("channel_id", chat)];
    let comment = text::write(caption, &sl.channels());
    if !caption.trim().is_empty() {
        form.push(("initial_comment", &comment));
    }
    if !parent.is_empty() {
        form.push(("thread_ts", parent));
    }
    let done = api.call("files.completeUploadExternal", &form).await?;
    Ok(shared_at(&done, chat).unwrap_or_default())
}

fn shared_at(done: &Value, chat: &str) -> Option<String> {
    let file = done.get("files")?.as_array()?.first()?;
    ["public", "private"].iter().find_map(|kind| {
        file.pointer(&format!("/shares/{kind}/{chat}/0/ts"))
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_place_and_what_it_shows() {
        let raw = json!({"files": [
            {"id": "F0", "mode": "tombstone"},
            {"id": "F1", "name": "report.pdf", "title": "Q3 report", "mimetype": "application/pdf", "size": 2048,
             "url_private": "https://files.slack.com/files-pri/T1-F1/report.pdf"},
        ]});
        assert_eq!(first_file(&raw).unwrap()["id"], "F1");
        let mut shown = Shown::default();
        dress(&raw, &mut shown);
        assert_eq!(
            (shown.title.as_str(), shown.mime.as_str(), shown.size),
            ("Q3 report", "application/pdf", 2048)
        );
        let clip = json!({"files": [{"id": "F2", "duration_ms": 12_500, "original_w": 640, "original_h": 480}]});
        let mut shown = Shown::default();
        dress(&clip, &mut shown);
        assert_eq!(
            (shown.seconds, shown.width, shown.height, shown.clip),
            (12, 640, 480, false)
        );
        let audio = json!({"files": [{"id": "F3", "name": "audio_message.m4a", "mimetype": "audio/mp4", "subtype": "slack_audio",
            "duration_ms": 2007, "transcription": {"status": "complete", "locale": "en-US", "preview": {"content": " see you at ten ", "has_more": false}}}]});
        let mut shown = Shown::default();
        dress(&audio, &mut shown);
        assert_eq!(
            (shown.clip, shown.seconds, shown.transcript.as_str()),
            (true, 2, "see you at ten")
        );
        assert_eq!(
            transcript(&json!({"transcription": {"status": "none"}})),
            ""
        );
        let media = Path::new("/m");
        assert_eq!(
            file_for(media, "C1", "1.0", "a/b.png"),
            Path::new("/m/C1/1.0-a_b.png")
        );
        assert_eq!(
            file_for(media, "C1", "1.0", ".bashrc"),
            Path::new("/m/C1/1.0-file.bashrc")
        );
        let long = file_for(media, "C1", "1.0", &format!("{}.c", "\u{6f22}".repeat(100)));
        assert_eq!(long.extension().unwrap(), "c");
        for path in [long.with_added_extension("part"), long] {
            assert!(path.file_name().unwrap().len() <= LONGEST_NAME_BYTES);
        }
        let done = json!({"ok": true, "files": [{"id": "F1", "shares": {"private": {"C1": [{"ts": "1700.000100"}]}}}]});
        assert_eq!(shared_at(&done, "C1").as_deref(), Some("1700.000100"));
        assert_eq!(shared_at(&done, "C2"), None);
    }
}
