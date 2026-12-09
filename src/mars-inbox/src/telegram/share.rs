//! Sharing a person (as a contact card) or a place, and the preview a link would get.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use grammers_client::media::{Downloadable, Photo, PhotoSize};
use grammers_client::message::InputMessage;
use grammers_session::types::PeerKind;
use grammers_tl_types as tl;
use log::warn;

use super::{Tg, sync};
use crate::store::Shown;

/// How long a link's preview is waited for, all told (Telegram may still be fetching it).
const PREVIEW_FOR: Duration = Duration::from_secs(3);
/// Previews kept in memory, so typing on past a link doesn't ask again.
const PREVIEWS_KEPT: usize = 32;

/// Shares a person (a chat's id) as a contact card: their number and name as this account
/// sees them. Someone whose number is hidden from you can't be shared.
pub async fn send_contact(tg: &Tg, chat: &str, person: &str) -> Result<String> {
    let client = tg.client()?;
    let who = sync::peer_ref(tg, person).await?;
    if who.id.kind() != PeerKind::User {
        bail!("only a person can be shared as a contact");
    }
    let users = client
        .invoke(&tl::functions::users::GetUsers {
            id: vec![who.into()],
        })
        .await?;
    let Some(tl::enums::User::User(user)) = users.into_iter().next() else {
        bail!("that person is gone")
    };
    let first = user.first_name.unwrap_or_default();
    let last = user.last_name.unwrap_or_default();
    let name = format!("{first} {last}").trim().to_string();
    let Some(phone) = user.phone.filter(|p| !p.is_empty()) else {
        bail!(
            "{}'s number isn't visible to you, so it can't be shared",
            if name.is_empty() { "Their" } else { &name }
        );
    };
    let media = tl::types::InputMediaContact {
        phone_number: phone,
        first_name: first,
        last_name: last,
        vcard: String::new(),
    };
    let peer = sync::peer_ref(tg, chat).await?;
    let sent = client
        .send_message(
            peer,
            InputMessage::new()
                .media(media)
                .reply_to(tg.reply_in(chat, "")),
        )
        .await?;
    Ok(tg.sent(&sent).await)
}

/// The place as Telegram takes it: a venue where it has a name, else a point on the map.
fn place(latitude: f64, longitude: f64, name: &str, address: &str) -> tl::enums::InputMedia {
    let geo_point: tl::enums::InputGeoPoint = tl::types::InputGeoPoint {
        lat: latitude,
        long: longitude,
        accuracy_radius: None,
    }
    .into();
    if name.trim().is_empty() {
        tl::types::InputMediaGeoPoint { geo_point }.into()
    } else {
        tl::types::InputMediaVenue {
            geo_point,
            title: name.trim().to_string(),
            address: address.trim().to_string(),
            provider: String::new(),
            venue_id: String::new(),
            venue_type: String::new(),
        }
        .into()
    }
}

pub async fn send_place(
    tg: &Tg,
    chat: &str,
    latitude: f64,
    longitude: f64,
    name: &str,
    address: &str,
) -> Result<String> {
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        bail!("that isn't a place on the map");
    }
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let sent = client
        .send_message(
            peer,
            InputMessage::new()
                .media(place(latitude, longitude, name, address))
                .reply_to(tg.reply_in(chat, "")),
        )
        .await?;
    Ok(tg.sent(&sent).await)
}

fn previews() -> &'static Mutex<HashMap<String, Shown>> {
    static PREVIEWS: std::sync::OnceLock<Mutex<HashMap<String, Shown>>> =
        std::sync::OnceLock::new();
    PREVIEWS.get_or_init(Mutex::default)
}

/// A short name for a link, for its picture's file.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

/// A link's page as the shell shows it (its picture aside).
fn shown(page: &tl::types::WebPage) -> Shown {
    Shown {
        kind: "text".to_string(),
        url: page.url.clone(),
        title: page
            .title
            .clone()
            .or_else(|| page.site_name.clone())
            .unwrap_or_default(),
        description: page.description.clone().unwrap_or_default(),
        ..Shown::default()
    }
}

/// The page's picture as a small file: its smallest size that is still clear (fetched, a few
/// kilobytes), else the blurry one that came along.
async fn picture(tg: &Tg, url: &str, photo: tl::enums::Photo) -> String {
    let path: PathBuf = tg.media.join(format!("preview_{:x}.jpg", hash(url)));
    if path.exists() {
        return path.to_string_lossy().into_owned();
    }
    let sizes = Photo::from_raw(photo).thumbs();
    let clear = sizes
        .iter()
        .filter_map(|size| match size {
            PhotoSize::Size(s) => Some((s.width.min(s.height), size)),
            _ => None,
        })
        .filter(|(side, _)| *side >= 160)
        .min_by_key(|(side, _)| *side)
        .map(|(_, size)| size);
    if let (Some(size), Ok(client)) = (clear, tg.client()) {
        let part = path.with_extension("part");
        match tokio::time::timeout(PREVIEW_FOR, client.download_media(size, &part)).await {
            Ok(Ok(())) if std::fs::rename(&part, &path).is_ok() => {
                return path.to_string_lossy().into_owned();
            }
            Ok(Err(e)) => warn!("a link preview's picture: {e}"),
            _ => {}
        }
        let _ = std::fs::remove_file(&part);
    }
    let blurry = sizes
        .iter()
        .filter(|s| matches!(s, PhotoSize::Stripped(_) | PhotoSize::Cached(_)))
        .find_map(Downloadable::to_data);
    match blurry {
        Some(data) if std::fs::write(&path, &data).is_ok() => path.to_string_lossy().into_owned(),
        _ => String::new(),
    }
}

/// The preview a link would go with (title empty: none). Telegram fetches the page; while it
/// is still at it, it is asked again a moment later, for a few seconds at most.
pub async fn link_preview(tg: &Tg, url: &str) -> Result<Shown> {
    let url = url.trim();
    if url.is_empty() {
        return Ok(Shown::default());
    }
    if let Some(kept) = previews().lock().unwrap().get(url) {
        return Ok(kept.clone());
    }
    let client = tg.client()?;
    let started = std::time::Instant::now();
    let mut wait = Duration::from_millis(500);
    let page = loop {
        let asked = tl::functions::messages::GetWebPagePreview {
            message: url.to_string(),
            entities: None,
        };
        let tl::enums::messages::WebPagePreview::Preview(found) =
            tokio::time::timeout(PREVIEW_FOR, client.invoke(&asked))
                .await
                .map_err(|_| anyhow!("the link's preview took too long"))??;
        match found.media {
            tl::enums::MessageMedia::WebPage(media) => match media.webpage {
                tl::enums::WebPage::Page(page) => break Some(page),
                tl::enums::WebPage::Pending(_) if started.elapsed() + wait < PREVIEW_FOR => {
                    tokio::time::sleep(wait).await;
                    wait *= 2;
                }
                _ => break None,
            },
            _ => break None,
        }
    };
    let Some(page) = page else {
        return Ok(Shown::default());
    };
    let mut preview = shown(&page);
    if let Some(photo) = page.photo {
        preview.thumb = picture(tg, url, photo).await;
    }
    let mut kept = previews().lock().unwrap();
    if kept.len() >= PREVIEWS_KEPT {
        kept.clear();
    }
    kept.insert(url.to_string(), preview.clone());
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_with_a_name_are_venues() {
        assert!(matches!(
            place(12.97, 77.59, "", "ignored"),
            tl::enums::InputMedia::GeoPoint(_)
        ));
        match place(12.97, 77.59, " Cubbon Park ", "Bengaluru") {
            tl::enums::InputMedia::Venue(venue) => {
                assert_eq!(venue.title, "Cubbon Park");
                assert_eq!(venue.address, "Bengaluru");
                let tl::enums::InputGeoPoint::Point(point) = venue.geo_point else {
                    panic!("no point")
                };
                assert_eq!((point.lat, point.long), (12.97, 77.59));
            }
            other => panic!("not a venue: {other:?}"),
        }
    }

    #[test]
    fn pages_shown() {
        let page = tl::types::WebPage {
            has_large_media: false,
            video_cover_photo: false,
            id: 1,
            url: "https://example.com".to_string(),
            display_url: "example.com".to_string(),
            hash: 0,
            r#type: None,
            site_name: Some("Example".to_string()),
            title: None,
            description: Some("A page".to_string()),
            photo: None,
            embed_url: None,
            embed_type: None,
            embed_width: None,
            embed_height: None,
            duration: None,
            author: None,
            document: None,
            cached_page: None,
            attributes: None,
        };
        let shown = shown(&page);
        assert_eq!(
            (
                shown.url.as_str(),
                shown.title.as_str(),
                shown.description.as_str()
            ),
            ("https://example.com", "Example", "A page")
        );
    }
}
