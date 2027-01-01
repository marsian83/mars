use crate::lock::lock;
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
use crate::bus::Place;
use crate::file_name::Part;
use crate::store::Shown;

const PREVIEW_FOR: Duration = Duration::from_secs(3);
const PREVIEWS_KEPT: usize = 32;
const CLEAR_SIDE_MIN: i32 = 160;

pub(super) async fn send_contact(tg: &Tg, chat: &str, person: &str) -> Result<String> {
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
        bail!(number_hidden(&name));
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

fn number_hidden(name: &str) -> String {
    let whose = if name.is_empty() {
        "Their".to_string()
    } else {
        format!("{name}'s")
    };
    format!("{whose} number isn't visible to you, so it can't be shared")
}

fn place(at: &Place<'_>) -> tl::enums::InputMedia {
    let Place {
        latitude,
        longitude,
        name,
        address,
    } = *at;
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

pub(super) async fn send_place(tg: &Tg, chat: &str, at: &Place<'_>) -> Result<String> {
    if !at.on_earth() {
        bail!("that isn't a place on the map");
    }
    let client = tg.client()?;
    let peer = sync::peer_ref(tg, chat).await?;
    let sent = client
        .send_message(
            peer,
            InputMessage::new()
                .media(place(at))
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

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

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

struct Picture {
    file: String,
    settled: bool,
}

async fn picture(tg: &Tg, url: &str, photo: tl::enums::Photo) -> Picture {
    let path: PathBuf = tg.media.join(format!("preview_{:x}.jpg", hash(url)));
    let whole = || Picture {
        file: path.to_string_lossy().into_owned(),
        settled: true,
    };
    if path.exists() {
        return whole();
    }
    let sizes = Photo::from_raw(photo).thumbs();
    let clear = sizes
        .iter()
        .filter_map(|size| match size {
            PhotoSize::Size(s) => Some((s.width.min(s.height), size)),
            _ => None,
        })
        .filter(|(side, _)| *side >= CLEAR_SIDE_MIN)
        .min_by_key(|(side, _)| *side)
        .map(|(_, size)| size);
    if let (Some(size), Ok(client)) = (clear, tg.client()) {
        let part = Part::of(&path);
        match tokio::time::timeout(PREVIEW_FOR, client.download_media(size, &part.path)).await {
            Ok(Ok(())) if part.put_in_place(&path).is_ok() => return whole(),
            Ok(Err(e)) => warn!("a link preview's picture: {e}"),
            _ => {}
        }
    }
    let blurry = sizes
        .iter()
        .filter(|s| matches!(s, PhotoSize::Stripped(_) | PhotoSize::Cached(_)))
        .find_map(Downloadable::to_data);
    let blurry_path = path.with_extension("blurry.jpg");
    let file = match blurry {
        Some(data) if std::fs::write(&blurry_path, &data).is_ok() => {
            blurry_path.to_string_lossy().into_owned()
        }
        _ => String::new(),
    };
    Picture {
        file,
        settled: clear.is_none(),
    }
}

pub(super) async fn link_preview(tg: &Tg, url: &str) -> Result<Shown> {
    let url = url.trim();
    if url.is_empty() {
        return Ok(Shown::default());
    }
    if let Some(kept) = lock(previews()).get(url) {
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
        let picture = picture(tg, url, photo).await;
        preview.thumb = picture.file;
        if !picture.settled {
            return Ok(preview);
        }
    }
    let mut kept = lock(previews());
    if kept.len() >= PREVIEWS_KEPT {
        kept.clear();
    }
    kept.insert(url.to_string(), preview.clone());
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::store::Store;
    use crate::telegram::session::SqlSession;

    #[test]
    fn places_with_a_name_are_venues() {
        let at = |name: &'static str, address: &'static str| Place {
            latitude: 12.97,
            longitude: 77.59,
            name,
            address,
        };
        assert!(matches!(
            place(&at("", "ignored")),
            tl::enums::InputMedia::GeoPoint(_)
        ));
        match place(&at(" Cubbon Park ", "Bengaluru")) {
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
    fn a_hidden_number_is_told_of_someone_with_or_without_a_name() {
        assert_eq!(
            number_hidden("Bob"),
            "Bob's number isn't visible to you, so it can't be shared"
        );
        assert_eq!(
            number_hidden(""),
            "Their number isn't visible to you, so it can't be shared"
        );
    }

    fn photo(sizes: Vec<tl::enums::PhotoSize>) -> tl::enums::Photo {
        tl::types::Photo {
            has_stickers: false,
            id: 1,
            access_hash: 0,
            file_reference: Vec::new(),
            date: 0,
            sizes,
            video_sizes: None,
            dc_id: 1,
        }
        .into()
    }

    #[tokio::test]
    async fn a_blurry_picture_does_not_take_the_place_of_a_clear_one_that_failed() {
        let dir = std::env::temp_dir().join(format!("mars-tg-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tg = Tg::new(
            Store::in_memory().unwrap(),
            SqlSession::open(Path::new(":memory:")).unwrap(),
            dir.clone(),
            dir.clone(),
        );
        let url = "https://example.com";
        let small: tl::enums::PhotoSize = tl::types::PhotoCachedSize {
            r#type: "i".to_string(),
            w: 40,
            h: 40,
            bytes: b"blurry".to_vec(),
        }
        .into();
        let large: tl::enums::PhotoSize = tl::types::PhotoSize {
            r#type: "m".to_string(),
            w: 320,
            h: 320,
            size: 9000,
        }
        .into();
        let failed = picture(&tg, url, photo(vec![small.clone(), large.clone()])).await;
        assert_eq!(std::fs::read(&failed.file).unwrap(), b"blurry");
        assert!(!failed.settled);
        let clear = dir.join(format!("preview_{:x}.jpg", hash(url)));
        assert!(!clear.exists());

        let only_small = picture(&tg, url, photo(vec![small.clone()])).await;
        assert_eq!(std::fs::read(&only_small.file).unwrap(), b"blurry");
        assert!(only_small.settled);

        std::fs::write(&clear, "clear").unwrap();
        let held = picture(&tg, url, photo(vec![small, large])).await;
        assert_eq!(std::fs::read(&held.file).unwrap(), b"clear");
        assert!(held.settled);
        std::fs::remove_dir_all(&dir).unwrap();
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
