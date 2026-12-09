use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use grammers_client::Client;
use grammers_client::media::{
    Contact, Document, Downloadable, Media, Photo, PhotoSize, Sticker, Venue, WebPage,
};
use grammers_client::message::Message;
use grammers_client::peer::Peer;
use grammers_tl_types as tl;
use log::{info, warn};

use super::sync::{self, document_attributes};
use super::{Tg, summary};
use crate::clock::rounded_secs;
use crate::store::{STATUS_CHAT, Shown};

const PICTURE_FOR: Duration = Duration::from_hours(168);
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

pub(super) fn cached_picture(pictures: &Path, chat: &str) -> String {
    let path = sync::picture_path(pictures, chat);
    if path.exists() {
        path.to_string_lossy().into_owned()
    } else {
        String::new()
    }
}

pub(super) async fn picture(tg: &Tg, peer: &Peer) -> Option<PathBuf> {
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
            std::fs::remove_file(&path).ok();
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

pub(super) fn forget(tg: &Tg, chat: &str, id: &str) {
    std::fs::remove_file(file_path(tg, chat, id, "thumb.jpg")).ok();
    if let Err(e) = tg.store.set_media(chat, id, "") {
        warn!("forgetting {chat}/{id}'s file: {e}");
    }
}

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

pub(super) fn dress(tg: &Tg, chat: &str, shown: &mut Shown) {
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
    shown.views = message.views.map_or(0, unsigned);
    if let Some(media) = &message.media {
        dress_media(tg, chat, shown, media);
    }
}

pub(super) fn dress_media(tg: &Tg, chat: &str, shown: &mut Shown, raw: &tl::enums::MessageMedia) {
    let Some(media) = Media::from_raw(raw.clone()) else {
        return;
    };
    match media {
        Media::Photo(photo) => dress_photo(tg, chat, shown, &photo),
        Media::Document(document) => dress_document(tg, chat, shown, &document),
        Media::Sticker(sticker) => dress_sticker(tg, chat, shown, &sticker),
        Media::Geo(geo) => {
            (shown.latitude, shown.longitude) = (geo.latitue(), geo.longitude());
        }
        Media::Venue(venue) => dress_venue(shown, &venue, raw),
        Media::Contact(contact) => dress_contact(shown, &contact),
        Media::WebPage(page) => dress_web_page(shown, &page),
        Media::Poll(poll) => super::polls::dress(&poll, shown),
        _ => {}
    }
}

fn unsigned(length: i32) -> u32 {
    u32::try_from(length).unwrap_or(0)
}

fn dress_photo(tg: &Tg, chat: &str, shown: &mut Shown, photo: &Photo) {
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
        (shown.width, shown.height) = (unsigned(w), unsigned(h));
    }
    shown.thumb = thumb(tg, chat, &shown.id, &photo.thumbs());
}

fn dress_document(tg: &Tg, chat: &str, shown: &mut Shown, document: &Document) {
    shown.size = document.size().unwrap_or(0) as u64;
    shown.mime = document.mime_type().unwrap_or_default().to_string();
    shown.title = document.name().unwrap_or_default().to_string();
    for attribute in document_attributes(document) {
        match attribute {
            tl::enums::DocumentAttribute::Video(video) => {
                (shown.width, shown.height) = (unsigned(video.w), unsigned(video.h));
                shown.seconds = u32::try_from(rounded_secs(video.duration)).unwrap_or(u32::MAX);
                shown.streams = video.supports_streaming;
            }
            tl::enums::DocumentAttribute::Audio(audio) => {
                shown.seconds = unsigned(audio.duration);
            }
            tl::enums::DocumentAttribute::Animated => shown.gif = true,
            _ => {}
        }
    }
    shown.thumb = thumb(tg, chat, &shown.id, &document.thumbs());
}

fn dress_sticker(tg: &Tg, chat: &str, shown: &mut Shown, sticker: &Sticker) {
    let document = &sticker.document;
    shown.animated = sticker.is_animated();
    for attribute in document_attributes(document) {
        if let tl::enums::DocumentAttribute::ImageSize(size) = attribute {
            (shown.width, shown.height) = (unsigned(size.w), unsigned(size.h));
        }
    }
    shown.thumb = thumb(tg, chat, &shown.id, &document.thumbs());
}

fn dress_venue(shown: &mut Shown, venue: &Venue, raw: &tl::enums::MessageMedia) {
    shown.title = venue.title().to_string();
    shown.description = venue.address().to_string();
    if let tl::enums::MessageMedia::Venue(venue) = raw
        && let tl::enums::GeoPoint::Point(point) = &venue.geo
    {
        (shown.latitude, shown.longitude) = (point.lat, point.long);
    }
}

fn dress_contact(shown: &mut Shown, contact: &Contact) {
    let name = format!("{} {}", contact.first_name(), contact.last_name());
    shown.title = name.trim().to_string();
    shown.people = vec![format!(
        "{}\t+{}\t",
        name.trim(),
        contact.phone_number().trim_start_matches('+')
    )];
}

fn dress_web_page(shown: &mut Shown, page: &WebPage) {
    if let tl::enums::WebPage::Page(page) = &page.raw.webpage {
        shown.url.clone_from(&page.url);
        shown.title = page
            .title
            .clone()
            .or_else(|| page.site_name.clone())
            .unwrap_or_default();
        shown.description = page.description.clone().unwrap_or_default();
    }
}

pub(super) async fn fetch(tg: &Tg, chat: &str, id: &str) -> Result<String> {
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
    let (kind, _) = summary::summary(&message);
    save(tg, client, &media, kind, &Target { chat, id }).await
}

pub(super) fn held_file(tg: &Tg, chat: &str, id: &str) -> Option<String> {
    let shown = tg.store.message(chat, id).ok().flatten()?;
    (!shown.media.is_empty() && Path::new(&shown.media).exists()).then_some(shown.media)
}

#[derive(Clone, Copy)]
pub(super) struct Target<'a> {
    pub(super) chat: &'a str,
    pub(super) id: &'a str,
}

pub(super) async fn save(
    tg: &Tg,
    client: &Client,
    media: &Media,
    kind: &str,
    target: &Target<'_>,
) -> Result<String> {
    let Target { chat, id } = *target;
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
    let fetched = download(tg, client, media, &part.0, target).await;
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

struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

async fn download(
    tg: &Tg,
    client: &Client,
    media: &Media,
    part: &Path,
    target: &Target<'_>,
) -> Result<()> {
    let Target { chat, id } = *target;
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

pub(super) async fn fetch_small(tg: &Tg, message: &Message) {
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
