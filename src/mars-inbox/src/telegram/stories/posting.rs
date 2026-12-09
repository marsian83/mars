use std::hash::{BuildHasher, Hasher};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow, bail};
use grammers_tl_types as tl;
use log::info;

use super::held::{gone, keep};
use super::listing::by_number;
use super::story::{number_of, parse_id, shape, story_id};
use crate::store::STATUS_CHAT;
use crate::telegram::{Tg, format};

#[derive(Debug, PartialEq)]
enum Posting {
    Photo,
    Video {
        width: i32,
        height: i32,
        seconds: f64,
    },
}

pub(super) fn random_id() -> i64 {
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    i64::from_ne_bytes(hasher.finish().to_ne_bytes())
}

fn posting_of(path: &str) -> Result<Posting> {
    let mut start = [0u8; 16];
    let read = std::fs::File::open(path)
        .and_then(|mut file| std::io::Read::read(&mut file, &mut start))?;
    let name = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match crate::mime::mime_of(&name, &start[..read]) {
        "image/jpeg" | "image/png" | "image/webp" => Ok(Posting::Photo),
        "video/mp4" => {
            let (width, height, seconds) = video_shape(path)
                .ok_or_else(|| anyhow!("the video's size couldn't be read (ffprobe)"))?;
            Ok(Posting::Video {
                width,
                height,
                seconds,
            })
        }
        _ => bail!("a story is a photo or a video (JPEG, PNG or MP4)"),
    }
}

fn video_shape(path: &str) -> Option<(i32, i32, f64)> {
    let probed = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .args([
            "stream=width,height:stream_side_data=rotation:format=duration",
            "-of",
            "default=nw=1",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    probed_shape(&String::from_utf8_lossy(&probed.stdout))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a rotation is a few hundred degrees at most, rounded first"
)]
fn quarter_turned(degrees: f64) -> bool {
    degrees.abs().round() as i64 % 180 == 90
}

fn probed_shape(probed: &str) -> Option<(i32, i32, f64)> {
    let (mut width, mut height, mut seconds, mut turned) = (0, 0, 0.0, false);
    for line in probed.lines() {
        match line.split_once('=') {
            Some(("width", v)) => width = v.parse().unwrap_or(0),
            Some(("height", v)) => height = v.parse().unwrap_or(0),
            Some(("duration", v)) => seconds = v.parse().unwrap_or(0.0),
            Some(("rotation", v)) => {
                turned = v.trim().parse::<f64>().is_ok_and(quarter_turned);
            }
            _ => {}
        }
    }
    if turned {
        (width, height) = (height, width);
    }
    (width > 0 && height > 0).then_some((width, height, seconds))
}

fn input_media(posting: &Posting, file: tl::enums::InputFile) -> tl::enums::InputMedia {
    match *posting {
        Posting::Photo => tl::types::InputMediaUploadedPhoto {
            spoiler: false,
            live_photo: false,
            file,
            stickers: None,
            ttl_seconds: None,
            video: None,
        }
        .into(),
        Posting::Video {
            width,
            height,
            seconds,
        } => tl::types::InputMediaUploadedDocument {
            nosound_video: false,
            force_file: false,
            spoiler: false,
            file,
            thumb: None,
            mime_type: "video/mp4".to_string(),
            attributes: vec![
                tl::types::DocumentAttributeVideo {
                    round_message: false,
                    supports_streaming: true,
                    nosound: false,
                    duration: seconds,
                    w: width,
                    h: height,
                    preload_prefix_size: None,
                    video_start_ts: None,
                    video_codec: None,
                }
                .into(),
            ],
            stickers: None,
            video_cover: None,
            video_timestamp: None,
            ttl_seconds: None,
        }
        .into(),
    }
}

pub(super) fn updates_in(updates: &tl::enums::Updates) -> Vec<&tl::enums::Update> {
    match updates {
        tl::enums::Updates::Updates(all) => all.updates.iter().collect(),
        tl::enums::Updates::Combined(all) => all.updates.iter().collect(),
        tl::enums::Updates::UpdateShort(one) => vec![&one.update],
        _ => Vec::new(),
    }
}

fn posted(
    updates: &tl::enums::Updates,
    random_id: i64,
) -> Option<(i32, Option<tl::enums::StoryItem>)> {
    let updates = updates_in(updates);
    let number = updates.iter().find_map(|update| match update {
        tl::enums::Update::StoryId(posted) if posted.random_id == random_id => Some(posted.id),
        _ => None,
    })?;
    let item = updates.into_iter().find_map(|update| match update {
        tl::enums::Update::Story(story) if number_of(&story.story) == Some(number) => {
            Some(story.story.clone())
        }
        _ => None,
    });
    Some((number, item))
}

pub(in crate::telegram) async fn post(tg: &Tg, path: &str, caption: &str) -> Result<String> {
    let file = path.to_string();
    let posting = tokio::task::spawn_blocking(move || posting_of(&file)).await??;
    let client = tg.client()?;
    let uploaded = client.upload_file(path).await?;
    let (plain, entities) = format::parse(caption.trim());
    let random_id = random_id();
    let updates = client
        .invoke(&tl::functions::stories::SendStory {
            pinned: false,
            noforwards: false,
            fwd_modified: false,
            peer: tl::enums::InputPeer::PeerSelf,
            media: input_media(&posting, uploaded.raw),
            media_areas: None,
            caption: (!plain.is_empty()).then_some(plain),
            entities: (!entities.is_empty()).then_some(entities),
            privacy_rules: vec![tl::enums::InputPrivacyRule::InputPrivacyValueAllowContacts],
            random_id,
            period: None,
            fwd_from_id: None,
            fwd_from_story: None,
            albums: None,
            music: None,
        })
        .await?;
    let (number, item) = posted(&updates, random_id)
        .ok_or_else(|| anyhow!("Telegram didn't say which story it made"))?;
    let me = tg.me();
    let item = match item {
        Some(item) => item,
        None => by_number(tg, client, &me, vec![number])
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("the new story is gone"))?,
    };
    let id = story_id(&me, number);
    if let tl::enums::StoryItem::Item(whole) = &item
        && let Some(story) = shape(&me, &me, 0, whole)
    {
        keep(tg, &story, &item, "")?;
        tg.store.set_media(STATUS_CHAT, &id, path)?;
    }
    info!("posted a story");
    tg.announce_message(STATUS_CHAT, &id).await;
    Ok(id)
}

pub(in crate::telegram) async fn delete(tg: &Tg, id: &str) -> Result<()> {
    let post = tg
        .store
        .message(STATUS_CHAT, id)?
        .ok_or_else(|| anyhow!("no such story"))?;
    if !post.me {
        bail!("only your own story can be deleted");
    }
    let (_, number) = parse_id(id).ok_or_else(|| anyhow!("not a story: {id}"))?;
    tg.client()?
        .invoke(&tl::functions::stories::DeleteStories {
            peer: tl::enums::InputPeer::PeerSelf,
            id: vec![number],
        })
        .await?;
    gone(tg, id).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{item, photo};
    use super::*;

    #[test]
    fn a_post_is_found_by_its_random_id() {
        let ours = tl::enums::StoryItem::from(item(11, photo(), None));
        let updates: tl::enums::Updates = tl::types::Updates {
            updates: vec![
                tl::types::UpdateStoryId {
                    id: 10,
                    random_id: 1,
                }
                .into(),
                tl::types::UpdateStoryId {
                    id: 11,
                    random_id: 2,
                }
                .into(),
                tl::types::UpdateStory {
                    peer: tl::types::PeerUser { user_id: 999 }.into(),
                    story: ours.clone(),
                }
                .into(),
            ],
            users: Vec::new(),
            chats: Vec::new(),
            date: 0,
            seq: 0,
        }
        .into();
        assert_eq!(posted(&updates, 2), Some((11, Some(ours))));
        assert_eq!(posted(&updates, 1), Some((10, None)));
        assert_eq!(posted(&updates, 3), None);
    }

    #[test]
    fn a_turned_video_is_measured_the_right_way_up() {
        assert_eq!(
            probed_shape("width=1920\nheight=1080\nrotation=-90\nduration=7.5\n"),
            Some((1080, 1920, 7.5))
        );
        assert_eq!(
            probed_shape("width=720\nheight=1280\nduration=3.0\n"),
            Some((720, 1280, 3.0))
        );
        assert_eq!(
            probed_shape("width=1920\nheight=1080\nrotation=-90.000000\n"),
            Some((1080, 1920, 0.0))
        );
        assert_eq!(
            probed_shape("width=1920\nheight=1080\nrotation=180\n"),
            Some((1920, 1080, 0.0))
        );
        assert_eq!(probed_shape(""), None);
    }

    #[test]
    fn a_story_is_a_photo_or_a_video() {
        let dir = std::env::temp_dir().join(format!("mars-inbox-stories-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let jpeg = dir.join("a.jpg");
        std::fs::write(&jpeg, b"\xFF\xD8\xFF\xE0rest").unwrap();
        assert_eq!(posting_of(jpeg.to_str().unwrap()).unwrap(), Posting::Photo);
        let text = dir.join("a.txt");
        std::fs::write(&text, b"hello").unwrap();
        assert!(posting_of(text.to_str().unwrap()).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
