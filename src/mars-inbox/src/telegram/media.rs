//! Pictures (people's, groups') and a message's photo or file. A message's media is asked
//! for again when it is fetched: Telegram's file references run out, so a kept one goes stale.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use grammers_client::Client;
use grammers_client::media::{Downloadable, Media, PhotoSize};
use grammers_client::message::Message;
use grammers_client::peer::Peer;
use grammers_tl_types as tl;
use log::{info, warn};

use super::Tg;
use super::sync::{self, document_attributes};
use crate::store::{STATUS_CHAT, Shown};

/// A picture is fetched again after this long (people change theirs).
const PICTURE_FOR: Duration = Duration::from_secs(7 * 24 * 3600);
/// A download says how far it has come no oftener than this.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// The chat's picture if we have one (fetched while syncing).
pub fn cached_picture(pictures: &Path, chat: &str) -> String {
    let path = sync::picture_path(pictures, chat);
    if path.exists() {
        path.to_string_lossy().into_owned()
    } else {
        String::new()
    }
}

/// Fetches a chat's small picture unless a recent one is kept. None: it has none.
pub async fn picture(tg: &Tg, peer: &Peer) -> Option<PathBuf> {
    let chat = sync::chat_id(peer.id());
    let path = sync::picture_path(&tg.pictures, &chat);
    let recent = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age < PICTURE_FOR));
    if recent {
        return Some(path);
    }
    let client = tg.client.get()?;
    match peer.photo(false).await {
        Ok(Some(photo)) => {
            let part = path.with_extension("part");
            match client.download_media(&photo, &part).await {
                Ok(()) => std::fs::rename(&part, &path).ok().map(|()| path),
                Err(e) => {
                    warn!("{chat}'s picture: {e}");
                    None
                }
            }
        }
        Ok(None) => {
            let _ = std::fs::remove_file(&path);
            None
        }
        Err(e) => {
            warn!("{chat}'s picture: {e}");
            path.exists().then_some(path)
        }
    }
}

fn extension(kind: &str, mime: &str, name: &str) -> String {
    if let Some((_, ext)) = name.rsplit_once('.')
        && !ext.is_empty()
        && ext.len() <= 5
        && ext.chars().all(char::is_alphanumeric)
    {
        return ext.to_lowercase();
    }
    match (kind, mime) {
        ("image", _) => "jpg",
        ("sticker", "application/x-tgsticker") => "tgs",
        ("sticker", "video/webm") => "webm",
        ("sticker", _) => "webp",
        ("voice", _) => "ogg",
        (_, "video/mp4") | ("video", _) => "mp4",
        (_, "audio/mpeg") => "mp3",
        (_, "audio/ogg") => "ogg",
        (_, "application/pdf") => "pdf",
        _ => "bin",
    }
    .to_string()
}

fn file_path(tg: &Tg, chat: &str, message: &str, ext: &str) -> PathBuf {
    let message = message.replace(':', "-");
    tg.media.join(format!("{chat}_{message}.{ext}"))
}

/// Drops what was fetched of a message whose photo or file was replaced.
pub(super) fn forget(tg: &Tg, chat: &str, id: &str) {
    let _ = std::fs::remove_file(file_path(tg, chat, id, "thumb.jpg"));
    if let Err(e) = tg.store.set_media(chat, id, "") {
        warn!("forgetting {chat}/{id}'s file: {e}");
    }
}

/// The small preview that comes inside a photo or video message, as a file to show.
fn thumb(tg: &Tg, chat: &str, message: &str, sizes: &[PhotoSize]) -> String {
    let path = file_path(tg, chat, message, "thumb.jpg");
    if path.exists() {
        return path.to_string_lossy().into_owned();
    }
    let data = sizes
        .iter()
        .filter(|size| matches!(size, PhotoSize::Stripped(_) | PhotoSize::Cached(_)))
        .find_map(Downloadable::to_data);
    match data {
        Some(data) if std::fs::write(&path, &data).is_ok() => path.to_string_lossy().into_owned(),
        _ => String::new(),
    }
}

/// Fills in what the kept message says beyond its line: size, shape, length, preview,
/// a document's name, a place, a contact.
pub fn dress(tg: &Tg, chat: &str, shown: &mut Shown) {
    if !shown.media.is_empty() && !Path::new(&shown.media).exists() {
        shown.media.clear();
    }
    if chat == STATUS_CHAT {
        super::stories::dress(tg, shown);
        return;
    }
    let Some(raw) = tg
        .store
        .raw(chat, &shown.id)
        .ok()
        .flatten()
        .and_then(|(raw, _)| raw)
    else {
        return;
    };
    let Some(tl::enums::Message::Message(message)) = sync::decode(&raw) else {
        return;
    };
    shown.buttons = super::buttons::rows(message.reply_markup.as_ref());
    shown.views = message.views.map_or(0, |views| views.max(0) as u32);
    if let Some(media) = &message.media {
        dress_media(tg, chat, shown, media);
    }
}

/// Fills in what a photo, file, place, contact, link or poll says beyond the line.
pub(super) fn dress_media(tg: &Tg, chat: &str, shown: &mut Shown, raw: &tl::enums::MessageMedia) {
    let Some(media) = Media::from_raw(raw.clone()) else {
        return;
    };
    match media {
        Media::Photo(photo) => {
            shown.size = photo.size().unwrap_or(0) as u64;
            if let Some(tl::enums::Photo::Photo(raw)) = &photo.raw.photo
                && let Some((w, h)) = raw
                    .sizes
                    .iter()
                    .filter_map(|s| match s {
                        tl::enums::PhotoSize::Size(s) => Some((s.w, s.h)),
                        tl::enums::PhotoSize::Progressive(s) => Some((s.w, s.h)),
                        _ => None,
                    })
                    .max_by_key(|(w, h)| w * h)
            {
                (shown.width, shown.height) = (w as u32, h as u32);
            }
            shown.thumb = thumb(tg, chat, &shown.id, &photo.thumbs());
        }
        Media::Document(document) => {
            shown.size = document.size().unwrap_or(0) as u64;
            shown.mime = document.mime_type().unwrap_or_default().to_string();
            shown.title = document.name().unwrap_or_default().to_string();
            for attribute in document_attributes(&document) {
                match attribute {
                    tl::enums::DocumentAttribute::Video(video) => {
                        (shown.width, shown.height) = (video.w as u32, video.h as u32);
                        shown.seconds = video.duration.round() as u32;
                        shown.streams = video.supports_streaming;
                    }
                    tl::enums::DocumentAttribute::Audio(audio) => {
                        shown.seconds = audio.duration as u32
                    }
                    tl::enums::DocumentAttribute::Animated => shown.gif = true,
                    _ => {}
                }
            }
            shown.thumb = thumb(tg, chat, &shown.id, &document.thumbs());
        }
        Media::Sticker(sticker) => {
            let document = &sticker.document;
            shown.animated = sticker.is_animated();
            for attribute in document_attributes(document) {
                if let tl::enums::DocumentAttribute::ImageSize(size) = attribute {
                    (shown.width, shown.height) = (size.w as u32, size.h as u32);
                }
            }
            shown.thumb = thumb(tg, chat, &shown.id, &document.thumbs());
        }
        Media::Geo(geo) => {
            (shown.latitude, shown.longitude) = (geo.latitue(), geo.longitude());
        }
        Media::Venue(venue) => {
            shown.title = venue.title().to_string();
            shown.description = venue.address().to_string();
            if let tl::enums::MessageMedia::Venue(venue) = raw
                && let tl::enums::GeoPoint::Point(point) = &venue.geo
            {
                (shown.latitude, shown.longitude) = (point.lat, point.long);
            }
        }
        Media::Contact(contact) => {
            let name = format!("{} {}", contact.first_name(), contact.last_name());
            shown.title = name.trim().to_string();
            shown.people = vec![format!(
                "{}\t+{}\t",
                name.trim(),
                contact.phone_number().trim_start_matches('+')
            )];
        }
        Media::WebPage(page) => {
            if let tl::enums::WebPage::Page(page) = &page.raw.webpage {
                shown.url = page.url.clone();
                shown.title = page
                    .title
                    .clone()
                    .or_else(|| page.site_name.clone())
                    .unwrap_or_default();
                shown.description = page.description.clone().unwrap_or_default();
            }
        }
        Media::Poll(poll) => super::polls::dress(&poll, shown),
        _ => {}
    }
}

/// Fetches a message's photo or file to the cache (once), and returns where it is.
pub async fn fetch(tg: &Tg, chat: &str, id: &str) -> Result<String> {
    if let Some(held) = held_file(tg, chat, id) {
        return Ok(held);
    }
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let found = client
        .get_messages_by_id(peer, &[sync::message_id(id)?])
        .await?;
    let Some(Some(message)) = found.into_iter().next() else {
        bail!("the message is gone")
    };
    let media = message
        .media()
        .ok_or_else(|| anyhow!("the message has nothing to fetch"))?;
    let (kind, _) = sync::summary(&message);
    save(tg, client, &media, kind, chat, id).await
}

/// The message's file, when it was fetched before and is still there.
pub(super) fn held_file(tg: &Tg, chat: &str, id: &str) -> Option<String> {
    let shown = tg.store.message(chat, id).ok().flatten()?;
    (!shown.media.is_empty() && Path::new(&shown.media).exists()).then_some(shown.media)
}

/// Downloads a message's media to the cache, keeps where it is, and tells the shell.
pub(super) async fn save(
    tg: &Tg,
    client: &Client,
    media: &Media,
    kind: &str,
    chat: &str,
    id: &str,
) -> Result<String> {
    let (mime, name) = match media {
        Media::Document(d) => (
            d.mime_type().unwrap_or_default().to_string(),
            d.name().unwrap_or_default().to_string(),
        ),
        Media::Sticker(s) => (
            s.document.mime_type().unwrap_or_default().to_string(),
            String::new(),
        ),
        _ => (String::new(), String::new()),
    };
    let path = file_path(tg, chat, id, &extension(kind, &mime, &name));
    let part = Part(path.with_extension("part"));
    let fetched = download(tg, client, media, &part.0, chat, id).await;
    if let Err(e) = fetched {
        if let Some(bus) = tg.bus.get() {
            bus.progress(chat, id, 0, 0).await;
        }
        bail!("fetching it: {e}");
    }
    std::fs::rename(&part.0, &path)?;
    let path = path.to_string_lossy().into_owned();
    tg.store.set_media(chat, id, &path)?;
    info!("fetched {chat}/{id}");
    tg.announce_message(chat, id).await;
    Ok(path)
}

/// A download's file while it comes: gone again unless it was put in its place, also when
/// the fetch is stopped (dropped) halfway.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Downloads a message's media into `part` a piece at a time, telling the shell how far it
/// has come (Progress) a few times a second at most.
async fn download(
    tg: &Tg,
    client: &Client,
    media: &Media,
    part: &Path,
    chat: &str,
    id: &str,
) -> Result<()> {
    let total = media.size().unwrap_or(0) as u64;
    let bus = tg.bus.get();
    if let Some(bus) = bus {
        bus.progress(chat, id, 0, total).await;
    }
    let mut file = std::fs::File::create(part)?;
    let mut pieces = client.iter_download(media);
    let (mut done, mut told) = (0u64, Instant::now());
    while let Some(piece) = pieces.next().await? {
        file.write_all(&piece)?;
        done += piece.len() as u64;
        if let Some(bus) = bus
            && told.elapsed() >= PROGRESS_EVERY
        {
            told = Instant::now();
            bus.progress(chat, id, done, total.max(done)).await;
        }
    }
    file.flush()?;
    Ok(())
}

/// Fetches small photos and stickers as they arrive (they show at once in the chat).
pub async fn fetch_small(tg: &Tg, message: &Message) {
    let small = match message.media() {
        Some(Media::Photo(photo)) => photo.size().is_some_and(|size| size < 300_000),
        Some(Media::Sticker(sticker)) => sticker.document.size().is_some_and(|size| size < 300_000),
        _ => false,
    };
    if small {
        let chat = sync::chat_id(message.peer_id());
        if let Err(e) = fetch(tg, &chat, &message.id().to_string()).await {
            warn!("fetching a photo of {chat}: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn extensions() {
        assert_eq!(
            super::extension("document", "application/pdf", "Report.PDF"),
            "pdf"
        );
        assert_eq!(super::extension("image", "", ""), "jpg");
        assert_eq!(super::extension("voice", "audio/ogg", ""), "ogg");
        assert_eq!(super::extension("document", "", "noext"), "bin");
        assert_eq!(
            super::extension("sticker", "application/x-tgsticker", ""),
            "tgs"
        );
    }
}
