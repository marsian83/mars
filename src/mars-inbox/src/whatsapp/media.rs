//! Pictures of people and groups, and a message's own photo or file, kept as files in the
//! cache (they can all be fetched again).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use log::warn;
use tokio::sync::watch;
use whatsapp_rust::download::{ClientDownloadError, DownloadLimits, Downloadable, MediaType};
use whatsapp_rust::media::{AudioOptions, DocumentOptions, ImageOptions, VideoOptions};
use whatsapp_rust::media::{audio_message, document_message, image_message, video_message};
use whatsapp_rust::prelude::*;
use whatsapp_rust::wacore::download::MediaDecryptionError;
use whatsapp_rust::wacore::media_retry::MediaRetryResult;
use whatsapp_rust::wacore_binary::JidExt;
use whatsapp_rust::waproto::codec;
use whatsapp_rust::{
    Client, MediaReuploadRequest, MessageId, MessageRef, ProfilePictureRequest,
    ProfilePictureTarget, ProfilePictureType, UploadOptions,
};

use super::{LOOKUP, Wa, is_group, now_secs, stream};
use crate::store::{Message, Store, status};

const PICTURE_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// A photo this size or smaller is fetched as it arrives, so it's there when you look.
pub const AUTO_FETCH_BYTES: u64 = 3 * 1024 * 1024;
/// Nothing bigger than this is fetched at all (a long video belongs on the phone).
const MAX_BYTES: u64 = 200 * 1024 * 1024;
/// Nor sent: the file is held in memory while it goes.
const MAX_SEND_BYTES: u64 = 64 * 1024 * 1024;

pub fn file_name(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

fn picture_path(pictures: &Path, who: &str) -> PathBuf {
    pictures.join(format!("{}.jpg", file_name(who)))
}

/// The picture we already hold for `who`, as a path; empty if none.
pub fn cached_picture(pictures: &Path, who: &str) -> String {
    let path = picture_path(pictures, who);
    match std::fs::metadata(&path) {
        Ok(meta) if meta.len() > 0 => path.to_string_lossy().into_owned(),
        _ => String::new(),
    }
}

/// `who`'s picture was looked up (it may have turned out to be none).
pub fn picture_known(pictures: &Path, who: &str) -> bool {
    picture_path(pictures, who).exists()
}

/// Drops what we hold of `who`'s picture: it changed.
pub fn forget_picture(pictures: &Path, who: &str) {
    let _ = std::fs::remove_file(picture_path(pictures, who));
}

/// The small profile picture, as a file. Fetched once, then kept for a week.
pub async fn picture(wa: &Wa, client: &Client, who: &Jid) -> Option<PathBuf> {
    let path = picture_path(&wa.pictures, &who.to_non_ad_string());
    let fresh = std::fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < PICTURE_AGE));
    if fresh {
        // An empty file is "has no picture, or we may not see it": remembered too.
        return std::fs::metadata(&path)
            .is_ok_and(|meta| meta.len() > 0)
            .then_some(path);
    }
    let target = if who.is_group() {
        ProfilePictureTarget::Group(who)
    } else {
        ProfilePictureTarget::Contact(who)
    };
    let request = ProfilePictureRequest::new(target, ProfilePictureType::Preview);
    let found = tokio::time::timeout(LOOKUP, client.pictures().lookup(request))
        .await
        .ok()?
        .ok()?;
    let Some(url) = found.found().map(|picture| picture.url.clone()) else {
        let _ = std::fs::write(&path, b"");
        return None;
    };
    let fetch = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        Ok(ureq::get(&url).call()?.body_mut().read_to_vec()?)
    });
    let bytes = tokio::time::timeout(LOOKUP, fetch).await.ok()?.ok()?.ok()?;
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

/// A photo's, video's or sticker's size as sent, and the small preview that came with it,
/// written once to a file beside where its media goes; how long a video or a voice message
/// lasts, how big a file is, a GIF, a sticker that moves.
pub fn dress(wa: &Wa, chat: &str, shown: &mut crate::store::Shown) {
    // (a file the cache has since lost is fetched again)
    if !shown.media.is_empty() && !Path::new(&shown.media).exists() {
        shown.media.clear();
    }
    if !matches!(
        shown.kind.as_str(),
        "image" | "video" | "sticker" | "voice" | "audio" | "document"
    ) {
        return;
    }
    let Some(raw) = wa
        .store
        .raw(chat, &shown.id)
        .ok()
        .flatten()
        .and_then(|(raw, _)| raw)
    else {
        return;
    };
    let Ok(message) = codec::message_decode(&raw) else {
        return;
    };
    let base = message.get_base_message();
    if let Some((_, _, size)) = downloadable(&message) {
        shown.size = size;
    }
    shown.album = super::incoming::album_of(&message);
    if let Some(m) = base.audio_message.as_option() {
        shown.seconds = m.seconds.unwrap_or(0);
    }
    if let Some(m) = base.video_message.as_option() {
        shown.seconds = m.seconds.unwrap_or(0);
        shown.gif = m.gif_playback == Some(true);
        let poster = poster_path(wa, chat, &shown.id);
        if poster.exists() {
            shown.poster = poster.to_string_lossy().into_owned();
        }
    }
    if let Some(m) = base.sticker_message.as_option() {
        shown.animated = m.is_animated == Some(true);
    }
    shown.streams = sidecar_of(&message).is_some();
    let (width, height, preview) = if let Some(m) = base.image_message.as_option() {
        (m.width, m.height, m.jpeg_thumbnail.as_deref())
    } else if let Some(m) = base.video_message.as_option() {
        (m.width, m.height, m.jpeg_thumbnail.as_deref())
    } else if let Some(m) = base.sticker_message.as_option() {
        (m.width, m.height, m.png_thumbnail.as_deref())
    } else {
        return;
    };
    shown.width = width.unwrap_or(0);
    shown.height = height.unwrap_or(0);
    // (a video keeps its preview as its poster; a photo needs one only until it is here)
    if let Some(preview) = preview.filter(|p| !p.is_empty())
        && (shown.media.is_empty() || shown.kind == "video")
    {
        shown.thumb = keep_thumb(wa, chat, &shown.id, preview);
    }
}

/// The small preview that came with a message, as a file beside where its media goes
/// (written once): its path.
pub fn keep_thumb(wa: &Wa, chat: &str, id: &str, preview: &[u8]) -> String {
    let path = wa
        .media
        .join(file_name(chat))
        .join(format!("{}.thumb", file_name(id)));
    if !path.exists() {
        let _ = std::fs::create_dir_all(path.parent().unwrap_or(&wa.media));
        let _ = std::fs::write(&path, preview);
    }
    path.to_string_lossy().into_owned()
}

/// A photo or a video as the other side sees it before fetching it.
#[derive(Default)]
struct Looked {
    width: u32,
    height: u32,
    seconds: u32,
    /// A small JPEG (WhatsApp's are about 100 px across).
    preview: Option<Vec<u8>>,
}

/// Its shape (the right way up), its length, and a small preview, by ffprobe and ffmpeg.
fn look_at(path: &str) -> Looked {
    use std::process::{Command, Stdio};
    let mut looked = Looked::default();
    let probed = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .args([
            "stream=width,height:stream_side_data=rotation:format=duration",
            "-of",
            "default=nw=1",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output();
    if let Ok(out) = probed {
        let mut turned = false;
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            match line.split_once('=') {
                Some(("width", v)) => looked.width = v.parse().unwrap_or(0),
                Some(("height", v)) => looked.height = v.parse().unwrap_or(0),
                Some(("duration", v)) => {
                    looked.seconds = v.parse::<f64>().map_or(0, |s| s.round() as u32)
                }
                Some(("rotation", v)) => turned = matches!(v.trim_start_matches('-'), "90" | "270"),
                _ => {}
            }
        }
        if turned {
            (looked.width, looked.height) = (looked.height, looked.width);
        }
    }
    let preview = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-i",
            path,
            "-frames:v",
            "1",
            "-vf",
            "scale=100:-2",
            "-f",
            "image2",
            "-c:v",
            "mjpeg",
        ])
        .args(["-q:v", "6", "pipe:1"])
        .stdin(Stdio::null())
        .output();
    looked.preview = preview
        .ok()
        .map(|out| out.stdout)
        .filter(|jpeg| jpeg.starts_with(b"\xFF\xD8"));
    looked
}

/// Where a video's first frame goes, beside where a fetched one is kept (a sent one stays
/// where it was, often somewhere of the user's own).
fn poster_path(wa: &Wa, chat: &str, id: &str) -> PathBuf {
    wa.media
        .join(file_name(chat))
        .join(format!("{}.poster.jpg", file_name(id)))
}

/// A video's first frame, sharp, for its place in the conversation (the preview that comes
/// with it is a blur).
async fn make_poster(video: PathBuf, poster: PathBuf) {
    let _ = tokio::task::spawn_blocking(move || {
        if let Some(dir) = poster.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-threads", "1", "-y", "-i"])
            .arg(&video)
            .args([
                "-frames:v",
                "1",
                "-vf",
                "scale='min(720,iw)':-2",
                "-q:v",
                "4",
            ])
            .arg(&poster)
            .stdin(std::process::Stdio::null())
            .status()
    })
    .await;
}

/// What of a message can be fetched: the part, the file's extension, its size.
fn downloadable(message: &wa::Message) -> Option<(&dyn Downloadable, String, u64)> {
    let base = message.get_base_message();
    let ext = |mime: Option<&str>, fallback: &str| -> String {
        let mime = mime.unwrap_or("").split(';').next().unwrap_or("");
        match mime {
            "image/jpeg" => "jpg",
            "image/png" => "png",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "video/mp4" => "mp4",
            "audio/ogg" => "ogg",
            "audio/mpeg" => "mp3",
            "audio/mp4" | "audio/aac" => "m4a",
            "application/pdf" => "pdf",
            _ => fallback,
        }
        .to_string()
    };
    if let Some(m) = base.image_message.as_option() {
        return Some((
            m,
            ext(m.mimetype.as_deref(), "jpg"),
            m.file_length.unwrap_or(0),
        ));
    }
    if let Some(m) = base.sticker_message.as_option() {
        return Some((
            m,
            ext(m.mimetype.as_deref(), "webp"),
            m.file_length.unwrap_or(0),
        ));
    }
    if let Some(m) = base.video_message.as_option() {
        return Some((
            m,
            ext(m.mimetype.as_deref(), "mp4"),
            m.file_length.unwrap_or(0),
        ));
    }
    if let Some(m) = base.audio_message.as_option() {
        return Some((
            m,
            ext(m.mimetype.as_deref(), "ogg"),
            m.file_length.unwrap_or(0),
        ));
    }
    if let Some(m) = base.document_message.as_option() {
        // A document keeps the ending its sender gave it.
        let named = m
            .file_name
            .as_deref()
            .and_then(|name| name.rsplit_once('.'))
            .map(|(_, end)| end);
        let end = match named {
            Some(end)
                if !end.is_empty()
                    && end.len() <= 5
                    && end.chars().all(|c| c.is_ascii_alphanumeric()) =>
            {
                end.to_ascii_lowercase()
            }
            _ => ext(m.mimetype.as_deref(), "bin"),
        };
        return Some((m, end, m.file_length.unwrap_or(0)));
    }
    None
}

/// Whether a message's media is small enough, and of a kind, to fetch unasked.
pub fn fetch_unasked(message: &wa::Message) -> bool {
    let base = message.get_base_message();
    let gif = base
        .video_message
        .as_option()
        .is_some_and(|video| video.gif_playback == Some(true));
    (base.image_message.as_option().is_some() || base.sticker_message.as_option().is_some() || gif)
        && downloadable(message).is_some_and(|(_, _, size)| size > 0 && size <= AUTO_FETCH_BYTES)
}

/// A fetch under way: where its file grows, whether it is checked as it comes, (once
/// it is over) how it ended, and the task it runs in when nobody's ask holds it (streamed).
pub struct Flight {
    pub partial: PathBuf,
    pub checks: bool,
    over: watch::Sender<Option<Result<String, String>>>,
    task: Mutex<Option<tokio::task::AbortHandle>>,
}

impl Flight {
    async fn landed(&self) -> Result<String> {
        let mut over = self.over.subscribe();
        loop {
            if let Some(result) = over.borrow_and_update().clone() {
                return result.map_err(|e| anyhow!(e));
            }
            if over.changed().await.is_err() {
                bail!("the fetch was dropped");
            }
        }
    }
}

/// What checks a video or voice message as it comes, if it came with that.
fn sidecar_of(message: &wa::Message) -> Option<stream::Sidecar> {
    let base = message.get_base_message();
    let (part, tags): (&dyn Downloadable, Option<&[u8]>) =
        if let Some(m) = base.video_message.as_option() {
            (m, m.streaming_sidecar.as_deref())
        } else {
            let m = base.audio_message.as_option()?;
            (m, m.streaming_sidecar.as_deref())
        };
    stream::Sidecar::new(part.media_key()?, part.app_info(), tags?)
}

/// The message's file, if it is here already.
fn have(wa: &Wa, chat: &str, id: &str) -> Result<Option<String>> {
    let Some((_raw, have)) = wa.store.raw(chat, id)? else {
        bail!("no such message")
    };
    Ok((!have.is_empty() && Path::new(&have).exists()).then_some(have))
}

fn flight_key(chat: &str, id: &str) -> String {
    format!("{chat}/{id}")
}

/// Who wants a message's file, which says what a fetch may do when the server no longer
/// has it (WhatsApp keeps media a few weeks): ask the sender's phone to upload it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Nobody yet (fetched as it arrived): the phone is never troubled for it.
    Unasked,
    /// On screen (a photo or a sticker of the chat that's open): the phone is asked once
    /// per message, as WhatsApp's own clients ask when one comes into view.
    Shown,
    /// Opened: the phone is asked whenever it's needed, as WhatsApp does on a tap.
    Opened,
}

/// Fetches a message's photo or file and returns where it is. Asked again, it's there
/// already; asked while it is being fetched, it waits for that.
pub async fn fetch(wa: &Wa, chat: &str, id: &str, ask: Ask) -> Result<String> {
    if let Some(path) = have(wa, chat, id)? {
        return Ok(path);
    }
    let under_way = wa
        .fetches
        .lock()
        .unwrap()
        .get(&flight_key(chat, id))
        .cloned();
    match under_way {
        Some(flight) => flight.landed().await,
        None => run(wa, chat, id, None, ask).await,
    }
}

/// A video to play as it comes: where its file grows (or is, whole), whether it is whole,
/// and whether it is checked as it comes (else it plays only once whole). Returns at once;
/// the fetch goes on, told by Progress and Checked, and the message comes again when done.
pub async fn stream(wa: &Wa, chat: &str, id: &str) -> Result<(String, bool, bool)> {
    if let Some(path) = have(wa, chat, id)? {
        return Ok((path, true, true));
    }
    let under_way = wa
        .fetches
        .lock()
        .unwrap()
        .get(&flight_key(chat, id))
        .cloned();
    if let Some(flight) = under_way {
        return Ok((
            flight.partial.to_string_lossy().into_owned(),
            false,
            flight.checks,
        ));
    }
    let (owned, chat_id, message_id) = (wa.arc()?, chat.to_string(), id.to_string());
    let (started, start) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        if let Err(e) = run(&owned, &chat_id, &message_id, Some(started), Ask::Opened).await {
            warn!("fetching {message_id}: {e}");
        }
    });
    match start.await {
        Ok(flight) => {
            *flight.task.lock().unwrap() = Some(task.abort_handle());
            Ok((
                flight.partial.to_string_lossy().into_owned(),
                false,
                flight.checks,
            ))
        }
        // (over before it began: it was here already, or it couldn't start)
        Err(_) => match have(wa, chat, id)? {
            Some(path) => Ok((path, true, true)),
            None => bail!("couldn't fetch it"),
        },
    }
}

/// Stops a streamed fetch of the message's file (one asked for through Media stops when
/// that ask is dropped).
pub fn cancel(wa: &Wa, chat: &str, id: &str) {
    let flight = wa
        .fetches
        .lock()
        .unwrap()
        .get(&flight_key(chat, id))
        .cloned();
    if let Some(task) = flight.and_then(|flight| flight.task.lock().unwrap().take()) {
        task.abort();
    }
}

/// The fetch itself: decrypted as it comes, straight to a file (a video is never held
/// whole in memory), checked as it comes where it can be, and told as it goes. The file
/// is there whole or not at all (a half file would be shown as a broken picture); the
/// message is announced again once it is.
async fn run(
    wa: &Wa,
    chat: &str,
    id: &str,
    started: Option<tokio::sync::oneshot::Sender<Arc<Flight>>>,
    ask: Ask,
) -> Result<String> {
    let Some((raw, _)) = wa.store.raw(chat, id)? else {
        bail!("no such message")
    };
    let raw = raw.ok_or_else(|| anyhow!("this message has nothing to fetch"))?;
    let message = codec::message_decode(&raw).map_err(|e| anyhow!("stored message: {e}"))?;
    let Some((_, ext, size)) = downloadable(&message) else {
        bail!("this message has nothing to fetch")
    };
    if size > MAX_BYTES {
        bail!("too big to fetch here ({} MB)", size / (1024 * 1024));
    }
    let dir = wa.media.join(file_name(chat));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.{ext}", file_name(id)));
    let client = wa.client()?;
    let partial = path.with_extension(format!("{ext}.part"));
    let flight = Arc::new(Flight {
        partial: partial.clone(),
        checks: sidecar_of(&message).is_some(),
        over: watch::channel(None).0,
        task: Mutex::new(None),
    });
    let key = flight_key(chat, id);
    wa.fetches
        .lock()
        .unwrap()
        .insert(key.clone(), flight.clone());
    if let Some(started) = started {
        let _ = started.send(flight.clone());
    }
    let courier = Network {
        wa,
        client,
        chat,
        id,
        partial,
        path,
        ext,
        size,
        flight,
        key,
        told: AtomicBool::new(false),
    };
    deliver(&wa.store, chat, id, message, ask, &courier).await
}

/// A download that didn't come: why, and whether that says the server no longer has the
/// file (refused, or no longer the file the message describes: its upload ran out).
struct Missed {
    gone: bool,
    why: anyhow::Error,
}

impl From<anyhow::Error> for Missed {
    fn from(why: anyhow::Error) -> Self {
        Self { gone: false, why }
    }
}

/// Whether a download's failure says the server no longer has the file.
fn gone(e: &ClientDownloadError) -> bool {
    use whatsapp_rust::ErrorChainExt;
    match e {
        ClientDownloadError::ReferenceRejected(_) => true,
        ClientDownloadError::HostsUnreachable(_) | ClientDownloadError::NoHostsAfterRefresh(_) => {
            matches!(e.http_status(), Some(401 | 403 | 404 | 410))
                || e.sources().any(|c| c.is::<MediaDecryptionError>())
        }
        ClientDownloadError::WriterCleanup { failure, .. } => gone(failure),
        _ => false,
    }
}

/// What a fetch does in the world: download, ask the phone, put the file in its place, say
/// how it went. (The network's own is `Network`; the rule of when to ask the phone, in
/// `deliver`, is the same for any.)
trait Courier {
    /// One download of the message's file.
    async fn transfer(&self, message: &wa::Message) -> Result<(), Missed>;
    /// The sender's phone asked to upload the file again: the message as it now is,
    /// pointing at the new copy; None if that didn't work out.
    async fn resend(&self, message: &wa::Message) -> Option<wa::Message>;
    /// The download came whole: the file in its place, and where that is.
    async fn finish(&self) -> Result<String>;
    /// It didn't: nothing half is left behind.
    fn discard(&self);
    /// How it ended, said to whoever waits for it (the message again once it has its file).
    async fn tell(&self, landed: &Result<String>);
}

/// Downloads, and when the server no longer has the file and `ask` allows, has the phone
/// upload it again, keeps where the new copy is, and downloads that; then says how it went.
async fn deliver(
    store: &Store,
    chat: &str,
    id: &str,
    mut message: wa::Message,
    ask: Ask,
    courier: &impl Courier,
) -> Result<String> {
    let mut fetched = courier.transfer(&message).await;
    if let Err(missed) = &fetched
        && may_reask(store, chat, id, &message, ask, missed.gone)
        && let Some(moved) = courier.resend(&message).await
    {
        message = moved;
        if let Err(e) = store.set_raw(chat, id, &codec::message_to_vec(&message)) {
            warn!("keeping where {id} now is: {e}"); // (the fetch goes on: its flight must land)
        }
        fetched = courier.transfer(&message).await;
    }
    let landed = match fetched {
        Ok(()) => courier.finish().await,
        Err(missed) => {
            courier.discard();
            Err(anyhow!(
                "couldn't fetch it (the phone may need to send it again): {}",
                missed.why
            ))
        }
    };
    courier.tell(&landed).await;
    landed
}

/// Whether a download that missed may ask the sender's phone to upload the file again:
/// always when it was opened; for a photo or a sticker on screen, only when the server no
/// longer has it, and once (kept in the store: not again after a restart either); never for
/// one nobody asked for.
fn may_reask(
    store: &Store,
    chat: &str,
    id: &str,
    message: &wa::Message,
    ask: Ask,
    gone: bool,
) -> bool {
    let first = || {
        store.reask(chat, id).unwrap_or_else(|e| {
            warn!("noting that {id} is asked for again: {e}");
            false
        })
    };
    match ask {
        Ask::Unasked => false,
        Ask::Shown => {
            let base = message.get_base_message();
            let picture = base.image_message.as_option().is_some()
                || base.sticker_message.as_option().is_some();
            gone && picture && first()
        }
        Ask::Opened => {
            first();
            true
        }
    }
}

/// A fetch over the network, into `partial`, then `path`.
struct Network<'a> {
    wa: &'a Wa,
    client: &'a Client,
    chat: &'a str,
    id: &'a str,
    partial: PathBuf,
    path: PathBuf,
    ext: String,
    size: u64,
    flight: Arc<Flight>,
    key: String,
    told: AtomicBool,
}

/// Dropped before it said how it ended (stopped): nothing half stays, and whoever waits
/// for it hears so.
impl Drop for Network<'_> {
    fn drop(&mut self) {
        if self.told.load(Ordering::Relaxed) {
            return;
        }
        self.discard();
        self.wa.fetches.lock().unwrap().remove(&self.key);
        self.flight
            .over
            .send_replace(Some(Err("stopped".to_string())));
        let Ok(wa) = self.wa.arc() else { return };
        let (chat, id) = (self.chat.to_string(), self.id.to_string());
        tokio::spawn(async move {
            if let Some(bus) = wa.bus() {
                bus.progress(&chat, &id, 0, 0).await;
            }
        });
    }
}

impl Courier for Network<'_> {
    async fn transfer(&self, message: &wa::Message) -> Result<(), Missed> {
        transfer(
            self.wa,
            self.client,
            self.chat,
            self.id,
            message,
            &self.partial,
            self.size,
        )
        .await
    }

    async fn resend(&self, message: &wa::Message) -> Option<wa::Message> {
        reuploaded(self.wa, self.client, self.chat, self.id, message).await
    }

    async fn finish(&self) -> Result<String> {
        finish(
            self.wa,
            self.chat,
            self.id,
            &self.partial,
            &self.path,
            &self.ext,
        )
        .await
    }

    fn discard(&self) {
        let _ = std::fs::remove_file(&self.partial);
    }

    async fn tell(&self, landed: &Result<String>) {
        let (wa, chat, id) = (self.wa, self.chat, self.id);
        self.told.store(true, Ordering::Relaxed);
        wa.fetches.lock().unwrap().remove(&self.key);
        let over = match landed {
            Ok(path) => Ok(path.clone()),
            Err(e) => Err(e.to_string()),
        };
        self.flight.over.send_replace(Some(over));
        let Some(bus) = wa.bus() else { return };
        match landed {
            Ok(_) => {
                bus.checked(chat, id, self.size).await;
                if let Ok(Some(shown)) = wa.store.message(chat, id) {
                    bus.message(chat, shown).await; // (as it is now it has its file)
                }
            }
            Err(_) => bus.progress(chat, id, 0, 0).await,
        }
    }
}

/// One download of a message's file into `partial`, checked as it comes where it can be,
/// and told (Progress, Checked) as it goes.
async fn transfer(
    wa: &Wa,
    client: &Client,
    chat: &str,
    id: &str,
    message: &wa::Message,
    partial: &Path,
    size: u64,
) -> Result<(), Missed> {
    let (part, _, _) = downloadable(message).ok_or_else(|| anyhow!("nothing to fetch"))?;
    let (writer, mut told) = stream::Checked::create(partial, sidecar_of(message))?;
    let bus = wa.bus();
    let download = client.download_to_writer(part, writer, DownloadLimits::default());
    tokio::pin!(download);
    let (mut said, mut when, mut checked, mut checked_when) =
        (0u64, Instant::now(), 0u64, Instant::now());
    let fetched = loop {
        tokio::select! {
            fetched = &mut download => break fetched,
            heard = told.changed() => {
                if heard.is_err() {
                    break (&mut download).await;
                }
                let got = *told.borrow_and_update();
                let Some(bus) = bus.as_ref() else { continue };
                // what may be played: the first of it at once, then ten times a second at most
                if got.checked > checked && (checked == 0 || checked_when.elapsed() >= Duration::from_millis(100)) {
                    (checked, checked_when) = (got.checked, Instant::now());
                    bus.checked(chat, id, checked).await;
                }
                // a few times a second at most, and only once a percent more has come
                if got.written.saturating_sub(said) * 100 >= size.max(1)
                    && when.elapsed() >= Duration::from_millis(150)
                {
                    (said, when) = (got.written, Instant::now());
                    bus.progress(chat, id, got.written, size).await;
                }
            }
        }
    };
    fetched.map(|_| ()).map_err(|e| Missed {
        gone: gone(&e),
        why: anyhow!("{e}"),
    })
}

/// Media the server no longer has, asked of the phone again (it uploads it anew): the
/// message as it now is, pointing at the new copy; None if that didn't work out.
async fn reuploaded(
    wa: &Wa,
    client: &Client,
    chat: &str,
    id: &str,
    message: &wa::Message,
) -> Option<wa::Message> {
    log::info!("{id} isn't on the server as it was: asking the phone to send it again");
    let Some(key) = media_key(message).and_then(|k| <[u8; 32]>::try_from(k).ok()) else {
        warn!("asking the phone for {id} again: it has no media key");
        return None;
    };
    let Some(shown) = wa.store.message(chat, id).ok().flatten() else {
        warn!("asking the phone for {id} again: the message isn't kept");
        return None;
    };
    let Ok(chat_jid) = chat.parse::<Jid>() else {
        warn!("asking the phone for {id} again: bad chat {chat}");
        return None;
    };
    let sender: Option<Jid> = if shown.me {
        None
    } else {
        shown.sender.parse().ok()
    };
    let target = match MessageId::new(id)
        .map_err(|e| e.to_string())
        .and_then(|mid| {
            MessageRef::new(&chat_jid, mid, sender.as_ref(), shown.me).map_err(|e| e.to_string())
        }) {
        Ok(target) => target,
        Err(e) => {
            warn!("asking the phone for {id} again: {e}");
            return None;
        }
    };
    let request = MediaReuploadRequest {
        target,
        media_key: &key,
    };
    let answer = tokio::time::timeout(
        Duration::from_secs(40),
        client.media_reupload().request(&request),
    )
    .await;
    match answer {
        Ok(Ok(MediaRetryResult::Success { direct_path })) => {
            log::info!("the phone sent {id} again");
            let mut moved = message.clone();
            set_direct_path(&mut moved, direct_path);
            Some(moved)
        }
        Ok(Ok(other)) => {
            warn!("asked the phone for {id} again: {other:?}");
            None
        }
        Ok(Err(e)) => {
            warn!("asked the phone for {id} again: {e}");
            None
        }
        Err(_) => {
            warn!("asked the phone for {id} again: no answer");
            None
        }
    }
}

macro_rules! each_media {
    ($message:expr, $m:ident => $body:expr) => {{
        let base: &mut wa::Message = $message;
        if let Some($m) = base.image_message.as_option_mut() {
            $body
        }
        if let Some($m) = base.video_message.as_option_mut() {
            $body
        }
        if let Some($m) = base.audio_message.as_option_mut() {
            $body
        }
        if let Some($m) = base.document_message.as_option_mut() {
            $body
        }
        if let Some($m) = base.sticker_message.as_option_mut() {
            $body
        }
    }};
}

fn media_key(message: &wa::Message) -> Option<Vec<u8>> {
    let base = message.get_base_message();
    base.image_message
        .as_option()
        .and_then(|m| m.media_key.clone())
        .or_else(|| {
            base.video_message
                .as_option()
                .and_then(|m| m.media_key.clone())
        })
        .or_else(|| {
            base.audio_message
                .as_option()
                .and_then(|m| m.media_key.clone())
        })
        .or_else(|| {
            base.document_message
                .as_option()
                .and_then(|m| m.media_key.clone())
        })
        .or_else(|| {
            base.sticker_message
                .as_option()
                .and_then(|m| m.media_key.clone())
        })
}

/// Points the message's file at a new copy (its own place on the server), wherever in its
/// wrappers it is (as get_base_message finds it: sent from another device of ours, in a
/// disappearing chat, view-once, a document with a caption, edited).
fn set_direct_path(message: &mut wa::Message, path: String) {
    let base = base_mut(message);
    // (the old full address goes too: a downloader trying it first would fetch the old copy)
    each_media!(&mut *base, m => { m.direct_path = Some(path.clone()); m.url = None; });
}

fn base_mut(message: &mut wa::Message) -> &mut wa::Message {
    macro_rules! into {
        ($current:ident, $field:ident) => {
            if $current
                .$field
                .as_option()
                .is_some_and(|w| w.message.as_option().is_some())
            {
                $current = $current
                    .$field
                    .as_option_mut()
                    .unwrap()
                    .message
                    .as_option_mut()
                    .unwrap();
            }
        };
    }
    let mut current = message;
    into!(current, device_sent_message);
    into!(current, ephemeral_message);
    into!(current, view_once_message);
    into!(current, view_once_message_v2);
    into!(current, view_once_message_v2_extension);
    into!(current, document_with_caption_message);
    into!(current, edited_message);
    current
}

/// A fetch that came whole: in its place, and a video's first frame made its poster.
async fn finish(
    wa: &Wa,
    chat: &str,
    id: &str,
    partial: &Path,
    path: &Path,
    ext: &str,
) -> Result<String> {
    std::fs::rename(partial, path)?;
    if ext == "mp4" {
        make_poster(path.to_path_buf(), poster_path(wa, chat, id)).await;
    }
    let path = path.to_string_lossy().into_owned();
    wa.store.set_media(chat, id, &path)?;
    Ok(path)
}

/// A file from disk as a message to send: a photo or a video as one (with `caption`),
/// anything else as a document under its own name, uploaded. (message, kind, file name)
pub async fn file_message(
    client: &Client,
    path: &str,
    caption: &str,
) -> Result<(wa::Message, &'static str, String)> {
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
    let bytes = tokio::task::spawn_blocking(move || std::fs::read(read)).await??;
    let name = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file")
        .to_string();
    let mime = crate::mime::mime_of(&name, &bytes);
    // A GIF or a WebP goes as a document: as a photo the phone would show a still, or nothing.
    let (kind, media_type) = match mime {
        "image/jpeg" | "image/png" => ("image", MediaType::Image),
        "video/mp4" => ("video", MediaType::Video),
        "audio/ogg" | "audio/mpeg" | "audio/mp4" | "audio/wav" | "audio/flac" => {
            ("audio", MediaType::Audio)
        }
        _ => ("document", MediaType::Document),
    };
    // what the other side shows before it fetches it: its shape, its length, a preview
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
    let message = match kind {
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
                .with_file_name(name.as_str())
                .with_title(name.as_str())
                .with_caption(caption)
                .with_mimetype(mime),
        ),
    };
    let mut message = message;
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
    // whatsapp-rust builds a video's "streaming sidecar" (the checks for playing it as it
    // comes) with its windows laid out unlike WhatsApp's own (stream.rs): one that doesn't
    // check out could stop the other side playing it. Without one, it is fetched whole
    // first, as many are.
    if let Some(video) = message.video_message.as_option_mut() {
        video.streaming_sidecar = None;
    }
    if let Some(audio) = message.audio_message.as_option_mut() {
        audio.streaming_sidecar = None;
    }
    Ok((message, kind, name))
}

/// Sends a file from disk: a photo or a video as one (with `caption`), anything else as a
/// document under its own name. Returns the new message's id.
pub async fn send_file(wa: &Wa, chat: &str, path: &str, caption: &str) -> Result<String> {
    let to: Jid = chat
        .parse()
        .map_err(|e| anyhow!("bad chat id {chat}: {e}"))?;
    let client = wa.client()?;
    let (mut message, kind, name) = file_message(client, path, caption).await?;
    super::mentions::mark(client, &to, &mut message, caption).await;
    let sent = super::send_in(wa, client, chat, to, message.clone()).await?;
    let id = sent.message_id.to_string();
    let text = super::incoming::summary(&message).map_or_else(|| name.clone(), |(_, text)| text);
    let raw = codec::message_to_vec(&message);
    let stored = Message {
        chat,
        id: &id,
        sender: "",
        sender_name: "",
        from_me: true,
        ts: now_secs(),
        kind,
        text: &text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    wa.store.add_message(&stored, is_group(chat), true)?;
    // It's on disk already: shown from where it is, fetched again only if that goes away.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_stays_in_its_folder() {
        assert_eq!(file_name("12@g.us/../x"), "12_g_us____x");
    }

    const CHAT: &str = "1@s.whatsapp.net";
    const NEW: &str = "/v/t62/new";

    /// A server that has a file only at NEW, a phone that uploads it there when asked
    /// (if it answers), and what the shell is told.
    struct Fake<'a> {
        store: &'a Store,
        id: &'a str,
        /// How a missed download looks: the server no longer has the file.
        gone: bool,
        answers: bool,
        tried: std::cell::RefCell<Vec<String>>,
        resent: std::cell::Cell<u32>,
        told: std::cell::RefCell<Vec<crate::store::Shown>>,
    }

    impl<'a> Fake<'a> {
        fn new(store: &'a Store, id: &'a str, gone: bool, answers: bool) -> Self {
            let (tried, resent, told) = Default::default();
            Self {
                store,
                id,
                gone,
                answers,
                tried,
                resent,
                told,
            }
        }
    }

    impl Courier for Fake<'_> {
        async fn transfer(&self, message: &wa::Message) -> Result<(), Missed> {
            let base = message.get_base_message();
            let at = base
                .image_message
                .as_option()
                .map(|m| m.direct_path.clone());
            let at = at.or_else(|| {
                base.video_message
                    .as_option()
                    .map(|m| m.direct_path.clone())
            });
            let at = at.flatten().unwrap_or_default();
            self.tried.borrow_mut().push(at.clone());
            if at == NEW {
                Ok(())
            } else {
                Err(Missed {
                    gone: self.gone,
                    why: anyhow!("refused"),
                })
            }
        }

        async fn resend(&self, message: &wa::Message) -> Option<wa::Message> {
            self.resent.set(self.resent.get() + 1);
            let mut moved = message.clone();
            set_direct_path(&mut moved, NEW.to_string());
            self.answers.then_some(moved)
        }

        async fn finish(&self) -> Result<String> {
            let path = format!("/media/{}.jpg", self.id);
            self.store.set_media(CHAT, self.id, &path)?;
            Ok(path)
        }

        fn discard(&self) {}

        async fn tell(&self, landed: &Result<String>) {
            if landed.is_ok()
                && let Ok(Some(shown)) = self.store.message(CHAT, self.id)
            {
                self.told.borrow_mut().push(shown);
            }
        }
    }

    fn photo(video: bool) -> wa::Message {
        let mut message = wa::Message::default();
        if video {
            let video = message.video_message.get_or_insert_default();
            (video.direct_path, video.url) =
                (Some("/v/t62/old".into()), Some("https://old".into()));
            video.media_key = Some(vec![7; 32]);
        } else {
            let image = message.image_message.get_or_insert_default();
            (image.direct_path, image.url) =
                (Some("/v/t62/old".into()), Some("https://old".into()));
            image.media_key = Some(vec![7; 32]);
        }
        message
    }

    fn keep(store: &Store, id: &str, message: &wa::Message) {
        let raw = codec::message_to_vec(message);
        let kind = if message.video_message.as_option().is_some() {
            "video"
        } else {
            "image"
        };
        let stored = Message {
            chat: CHAT,
            id,
            sender: CHAT,
            sender_name: "",
            from_me: false,
            ts: 1,
            kind,
            text: "",
            quoted: "",
            quoted_id: "",
            status: status::DELIVERED,
            raw: Some(&raw),
        };
        store.add_message(&stored, false, false).unwrap();
    }

    async fn shown(store: &Store, id: &str, ask: Ask, fake: &Fake<'_>) -> Result<String> {
        let (raw, _) = store.raw(CHAT, id).unwrap().unwrap();
        let message = codec::message_decode(&raw.unwrap()).unwrap();
        deliver(store, CHAT, id, message, ask, fake).await
    }

    #[tokio::test]
    async fn expired_photos_are_asked_again_once() {
        let file = std::env::temp_dir().join(format!("mars-inbox-reask-{}.db", std::process::id()));
        let store = Store::open(&file).unwrap();
        for id in ["album-1", "album-2", "arrived", "clip", "offline"] {
            keep(&store, id, &photo(id == "clip"));
        }

        // on screen and gone from the server: asked once, kept where it now is, published
        let fake = Fake::new(&store, "album-1", true, true);
        assert_eq!(
            shown(&store, "album-1", Ask::Shown, &fake).await.unwrap(),
            "/media/album-1.jpg"
        );
        assert_eq!(*fake.tried.borrow(), ["/v/t62/old", NEW]);
        assert_eq!(fake.resent.get(), 1);
        let (raw, _) = store.raw(CHAT, "album-1").unwrap().unwrap();
        let kept = codec::message_decode(&raw.unwrap()).unwrap();
        let image = kept.image_message.as_option().unwrap();
        assert_eq!(
            (image.direct_path.as_deref(), image.url.as_deref()),
            (Some(NEW), None)
        );
        let told = fake.told.take();
        assert_eq!(told.len(), 1);
        assert_eq!(
            (told[0].id.as_str(), told[0].media.as_str()),
            ("album-1", "/media/album-1.jpg")
        );

        // the phone didn't answer: not asked again on screen, even after a restart
        let fake = Fake::new(&store, "album-2", true, false);
        assert!(shown(&store, "album-2", Ask::Shown, &fake).await.is_err());
        drop(store);
        let store = Store::open(&file).unwrap();
        let fake = Fake::new(&store, "album-2", true, true);
        assert!(shown(&store, "album-2", Ask::Shown, &fake).await.is_err());
        assert_eq!((fake.resent.get(), fake.told.borrow().len()), (0, 0));
        // but opened, it is, as on a tap
        assert!(shown(&store, "album-2", Ask::Opened, &fake).await.is_ok());
        assert_eq!(fake.resent.get(), 1);

        // fetched as it arrived, or a video on screen: the phone is never troubled
        let fake = Fake::new(&store, "arrived", true, true);
        assert!(shown(&store, "arrived", Ask::Unasked, &fake).await.is_err());
        let clip = Fake::new(&store, "clip", true, true);
        assert!(shown(&store, "clip", Ask::Shown, &clip).await.is_err());
        assert_eq!((fake.resent.get(), clip.resent.get()), (0, 0));

        // a miss that isn't the server's (offline) doesn't use up the one ask
        let fake = Fake::new(&store, "offline", false, true);
        assert!(shown(&store, "offline", Ask::Shown, &fake).await.is_err());
        assert_eq!(fake.resent.get(), 0);
        let fake = Fake::new(&store, "offline", true, true);
        assert!(shown(&store, "offline", Ask::Shown, &fake).await.is_ok());
        assert_eq!(fake.resent.get(), 1);

        drop(store);
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", file.display()));
        }
    }
}
