//! Stories: what people post for a day or so (a photo or a video with a caption), and ours.
//! Kept as messages of the Status chat (STATUS_CHAT, in no chat list), each by
//! "<poster>:<story>", so the shell shows them as it shows WhatsApp's Status: fetched,
//! shown, seen and deleted as messages are. Each is gone when Telegram says it expires.
//!
//! Seen: Telegram keeps, per poster, the newest story read; looking at one here reads up to
//! it, and the poster finds you among its viewers. Muted: the posters Telegram calls
//! hidden, whose stories it lists apart. Ours go to your contacts, as Telegram's apps post
//! them unless told otherwise.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow, bail};
use grammers_client::Client;
use grammers_client::media::Media;
use grammers_client::message::{InputMessage, Message};
use grammers_session::types::{PeerId, PeerRef};
use grammers_tl_types::{self as tl, Deserializable, Serializable};
use log::{info, warn};
use tokio::sync::Notify;

use super::{Tg, format, media, sync};
use crate::store::{self, STATUS_CHAT, Shown, preview, status};

/// A listing older than this is asked for again when the shell next lists the stories.
const REFRESH_AFTER: Duration = Duration::from_secs(10 * 60);
/// A listing that failed is tried again after this long, not each time the shell asks.
const RETRY_AFTER: Duration = Duration::from_secs(60);
/// More than anyone's contacts post at once: every story held is among these.
const HELD_AT_MOST: u32 = 5000;
const MUTED_KEY: &str = "story_hidden";

/// What is known of the stories beyond the store: when they were last listed, and when
/// each held one expires.
#[derive(Default)]
pub struct Stories {
    listed_at: Mutex<Option<Instant>>,
    listing: AtomicBool,
    expiries: Mutex<HashMap<String, i64>>,
    expiry_added: Notify,
}

/// A story's message id.
pub fn story_id(poster: &str, story: i32) -> String {
    format!("{poster}:{story}")
}

/// The poster and the story number of a story's message id.
pub fn parse_id(id: &str) -> Option<(&str, i32)> {
    let (poster, story) = id.rsplit_once(':')?;
    sync::peer_id(poster)?;
    Some((poster, story.parse().ok()?))
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// A story as the store keeps it.
#[derive(Debug, PartialEq)]
struct Story {
    id: String,
    sender: String,
    from_me: bool,
    ts: i64,
    expires: i64,
    kind: &'static str,
    text: String,
    seen: bool,
}

impl Story {
    fn status(&self) -> u32 {
        if self.seen {
            status::READ
        } else {
            status::SENT
        }
    }
}

/// "image" or "video", for what a story shows; None for what the Status strip can't.
fn kind_of(media: &tl::enums::MessageMedia) -> Option<&'static str> {
    match media {
        tl::enums::MessageMedia::Photo(photo) if photo.photo.is_some() => Some("image"),
        tl::enums::MessageMedia::Document(document) => match &document.document {
            Some(tl::enums::Document::Document(document))
                if document
                    .attributes
                    .iter()
                    .any(|a| matches!(a, tl::enums::DocumentAttribute::Video(_))) =>
            {
                Some("video")
            }
            _ => None,
        },
        _ => None,
    }
}

/// Which photo or file a story shows.
fn media_of(media: &tl::enums::MessageMedia) -> Option<i64> {
    match media {
        tl::enums::MessageMedia::Photo(photo) => match &photo.photo {
            Some(tl::enums::Photo::Photo(photo)) => Some(photo.id),
            _ => None,
        },
        tl::enums::MessageMedia::Document(document) => match &document.document {
            Some(tl::enums::Document::Document(document)) => Some(document.id),
            _ => None,
        },
        _ => None,
    }
}

/// A story of `poster` as kept; seen when it is someone else's at or below `read_up_to`.
fn shape(poster: &str, me: &str, read_up_to: i32, item: &tl::types::StoryItem) -> Option<Story> {
    let kind = kind_of(&item.media)?;
    let from_me = poster == me;
    let caption = item.caption.as_deref().unwrap_or_default();
    Some(Story {
        id: story_id(poster, item.id),
        sender: poster.to_string(),
        from_me,
        ts: i64::from(item.date),
        expires: i64::from(item.expire_date),
        kind,
        text: store::labelled(
            if kind == "video" { "Video" } else { "Photo" },
            &format::marked(caption, item.entities.as_deref().unwrap_or_default()),
        ),
        seen: !from_me && item.id <= read_up_to,
    })
}

/// Keeps a story (or what changed of one held: seen, its caption, its views). True when the
/// shell should hear of it.
fn keep(tg: &Tg, story: &Story, item: &tl::enums::StoryItem, name: &str) -> Result<bool> {
    let raw = item.to_bytes();
    tg.stories
        .expiries
        .lock()
        .unwrap()
        .insert(story.id.clone(), story.expires);
    tg.stories.expiry_added.notify_one();
    let added = tg.store.add_message(
        &store::Message {
            chat: STATUS_CHAT,
            id: &story.id,
            sender: &story.sender,
            sender_name: name,
            from_me: story.from_me,
            ts: story.ts,
            kind: story.kind,
            text: &story.text,
            quoted: "",
            quoted_id: "",
            status: story.status(),
            raw: Some(&raw),
        },
        false,
        false,
    )?;
    if added {
        return Ok(true);
    }
    let held = tg
        .store
        .raw(STATUS_CHAT, &story.id)?
        .and_then(|(raw, _)| raw);
    let mut changed = held.as_deref() != Some(raw.as_slice());
    if let tl::enums::StoryItem::Item(new) = item
        && let Some(old) = held.as_deref().and_then(decode)
        && media_of(&old.media) != media_of(&new.media)
    {
        media::forget(tg, STATUS_CHAT, &story.id);
    }
    tg.store.set_raw(STATUS_CHAT, &story.id, &raw)?;
    if story.seen {
        changed |= tg.store.set_seen(STATUS_CHAT, &story.id)?;
    }
    if tg
        .store
        .message(STATUS_CHAT, &story.id)?
        .is_some_and(|held| held.text != story.text)
    {
        changed |= tg.store.edit_message(STATUS_CHAT, &story.id, &story.text)?;
    }
    Ok(changed)
}

/// A story is no more (deleted by whoever posted it, or expired).
async fn gone(tg: &Tg, id: &str) {
    tg.stories.expiries.lock().unwrap().remove(id);
    if tg.store.delete_message(STATUS_CHAT, id).unwrap_or(false)
        && let Some(bus) = tg.bus.get()
    {
        bus.deleted(STATUS_CHAT, id).await;
    }
}

/// The ids of the stories held.
fn held(tg: &Tg) -> Vec<String> {
    tg.store
        .messages(STATUS_CHAT, 0, HELD_AT_MOST)
        .map(|rows| rows.into_iter().map(|shown| shown.id).collect())
        .unwrap_or_default()
}

fn decode(raw: &[u8]) -> Option<tl::types::StoryItem> {
    match tl::enums::StoryItem::from_bytes(raw).ok()? {
        tl::enums::StoryItem::Item(item) => Some(*item),
        _ => None,
    }
}

/// The story as kept, from the store.
fn kept_item(tg: &Tg, id: &str) -> Option<tl::types::StoryItem> {
    decode(&tg.store.raw(STATUS_CHAT, id).ok()??.0?)
}

/// Fills in a story's photo or video: size, shape, length, preview; and, for one of ours,
/// how many have seen it.
pub fn dress(tg: &Tg, shown: &mut Shown) {
    let Some(item) = kept_item(tg, &shown.id) else {
        return;
    };
    media::dress_media(tg, STATUS_CHAT, shown, &item.media);
    if shown.me
        && let Some(tl::enums::StoryViews::Views(views)) = &item.views
    {
        shown.views = u32::try_from(views.views_count).unwrap_or(0);
    }
}

/// Full stories of `poster` by number (a listing leaves some out, "skipped").
async fn by_number(
    tg: &Tg,
    client: &Client,
    poster: &str,
    numbers: Vec<i32>,
) -> Result<Vec<tl::enums::StoryItem>> {
    let peer = if poster == tg.me() {
        tl::enums::InputPeer::PeerSelf
    } else {
        sync::peer_ref(tg, poster).await?.into()
    };
    let tl::enums::stories::Stories::Stories(found) = client
        .invoke(&tl::functions::stories::GetStoriesById { peer, id: numbers })
        .await?;
    sync::remember_peers(tg, client, found.users, found.chats).await;
    Ok(found.stories)
}

/// One poster's stories from a listing: kept, the skipped ones fetched whole. Returns the
/// poster, the ids listed, and the ids the shell should hear of.
async fn take_poster(
    tg: &Tg,
    client: &Client,
    stories: tl::enums::PeerStories,
    names: &HashMap<String, String>,
) -> (String, Vec<String>, Vec<String>) {
    let tl::enums::PeerStories::Stories(stories) = stories;
    let poster = sync::chat_id(PeerId::from(stories.peer));
    let read_up_to = stories.max_read_id.unwrap_or(0);
    let listed = stories
        .stories
        .iter()
        .filter_map(number_of)
        .map(|n| story_id(&poster, n))
        .collect();
    let skipped: Vec<i32> = stories
        .stories
        .iter()
        .filter_map(|item| match item {
            tl::enums::StoryItem::Skipped(skipped) => Some(skipped.id),
            _ => None,
        })
        .collect();
    let mut items = stories.stories;
    if !skipped.is_empty() {
        match by_number(tg, client, &poster, skipped).await {
            Ok(found) => items.extend(found),
            Err(e) => warn!("{poster}'s stories: {e}"),
        }
    }
    let name = names.get(&poster).map_or("", String::as_str);
    let mut changed = Vec::new();
    for item in &items {
        let tl::enums::StoryItem::Item(whole) = item else {
            continue;
        };
        let Some(story) = shape(&poster, &tg.me(), read_up_to, whole) else {
            continue;
        };
        match keep(tg, &story, item, name) {
            Ok(true) => changed.push(story.id),
            Ok(false) => {}
            Err(e) => warn!("keeping a story: {e}"),
        }
    }
    (poster, listed, changed)
}

fn number_of(item: &tl::enums::StoryItem) -> Option<i32> {
    match item {
        tl::enums::StoryItem::Item(item) => Some(item.id),
        tl::enums::StoryItem::Skipped(item) => Some(item.id),
        tl::enums::StoryItem::Deleted(_) => None,
    }
}

/// Everyone's stories as Telegram lists them now (the hidden posters' too, and ours): kept,
/// the shell told of what's new or changed, and what's no longer listed gone.
pub async fn list(tg: &Tg) -> Result<()> {
    let client = tg.client()?;
    let before = held(tg);
    let mut listed = HashSet::new();
    let mut changed = Vec::new();
    let mut hidden = Vec::new();
    let mut shown = Vec::new();
    for hidden_ones in [false, true] {
        let mut state = None;
        loop {
            let answer = client
                .invoke(&tl::functions::stories::GetAllStories {
                    next: state.is_some(),
                    hidden: hidden_ones,
                    state: state.clone(),
                })
                .await?;
            let tl::enums::stories::AllStories::Stories(all) = answer else {
                break;
            };
            let names = sync::remember_peers(tg, client, all.users, all.chats).await;
            for stories in all.peer_stories {
                let (poster, ids, news) = take_poster(tg, client, stories, &names).await;
                listed.extend(ids);
                changed.extend(news);
                if hidden_ones {
                    hidden.push(poster);
                } else {
                    shown.push(poster);
                }
            }
            if !all.has_more {
                break;
            }
            state = Some(all.state);
        }
    }
    let tl::enums::stories::PeerStories::Stories(ours) = client
        .invoke(&tl::functions::stories::GetPeerStories {
            peer: tl::enums::InputPeer::PeerSelf,
        })
        .await?;
    let names = sync::remember_peers(tg, client, ours.users, ours.chats).await;
    let (_, ids, news) = take_poster(tg, client, ours.stories, &names).await;
    listed.extend(ids);
    changed.extend(news);

    let mut muted_now = muted(tg);
    muted_now.retain(|poster| !shown.contains(poster));
    muted_now.extend(hidden);
    set_muted(tg, &muted_now);
    for id in &changed {
        tg.announce_message(STATUS_CHAT, id).await;
    }
    let mut dropped = 0;
    for id in before.into_iter().filter(|id| !listed.contains(id)) {
        gone(tg, &id).await;
        dropped += 1;
    }
    *tg.stories.listed_at.lock().unwrap() = Some(Instant::now());
    info!(
        "stories: {} listed, {} new or changed, {dropped} gone",
        listed.len(),
        changed.len()
    );
    Ok(())
}

/// Lists the stories again unless that was done lately (or is under way).
pub fn list_if_old(tg: &Arc<Tg>) {
    let recent = tg
        .stories
        .listed_at
        .lock()
        .unwrap()
        .is_some_and(|at| at.elapsed() < REFRESH_AFTER);
    if recent || tg.stories.listing.swap(true, Ordering::SeqCst) {
        return;
    }
    let tg = tg.clone();
    tokio::spawn(async move {
        if let Err(e) = list(&tg).await {
            warn!("listing stories: {e}");
            *tg.stories.listed_at.lock().unwrap() =
                Instant::now().checked_sub(REFRESH_AFTER - RETRY_AFTER);
        }
        tg.stories.listing.store(false, Ordering::SeqCst);
    });
}

/// A story posted, changed or deleted, as Telegram tells it.
pub async fn on_story(tg: &Arc<Tg>, peer: tl::enums::Peer, item: tl::enums::StoryItem) {
    let poster = sync::chat_id(PeerId::from(peer));
    let items = match item {
        tl::enums::StoryItem::Deleted(deleted) => {
            return gone(tg, &story_id(&poster, deleted.id)).await;
        }
        tl::enums::StoryItem::Skipped(skipped) => match tg.client() {
            Ok(client) => by_number(tg, client, &poster, vec![skipped.id])
                .await
                .unwrap_or_else(|e| {
                    warn!("{poster}'s new story: {e}");
                    Vec::new()
                }),
            Err(_) => return,
        },
        whole => vec![whole],
    };
    let name = tg.store.group_name(&poster).unwrap_or_else(|| {
        let known = tg.store.name_of(&poster, "", false);
        if known == crate::store::fallback_name(&poster) {
            String::new()
        } else {
            known
        }
    });
    for item in &items {
        let tl::enums::StoryItem::Item(whole) = item else {
            continue;
        };
        let Some(story) = shape(&poster, &tg.me(), 0, whole) else {
            continue;
        };
        if !keep(tg, &story, item, &name).unwrap_or(false) {
            continue;
        }
        tg.announce_message(STATUS_CHAT, &story.id).await;
        if story.kind == "image" {
            let (tg, id) = (tg.clone(), story.id.clone());
            tokio::spawn(async move {
                if let Err(e) = fetch(&tg, &id).await {
                    warn!("a story's photo: {e}");
                }
            });
        }
    }
}

/// `poster`'s stories up to `up_to` were read (here, or on another device).
pub async fn on_read(tg: &Tg, peer: tl::enums::Peer, up_to: i32) {
    read_up_to(tg, &sync::chat_id(PeerId::from(peer)), up_to).await;
}

async fn read_up_to(tg: &Tg, poster: &str, up_to: i32) {
    for id in held(tg) {
        let Some((of, number)) = parse_id(&id) else {
            continue;
        };
        if of == poster && number <= up_to && tg.store.set_seen(STATUS_CHAT, &id).unwrap_or(false) {
            tg.announce_message(STATUS_CHAT, &id).await;
        }
    }
}

/// The held stories whose time is up at `now`.
fn due(expiries: &HashMap<String, i64>, now: i64) -> Vec<String> {
    expiries
        .iter()
        .filter(|(_, at)| **at <= now)
        .map(|(id, _)| id.clone())
        .collect()
}

/// Clears each story away when it expires, from now on.
pub fn sweep(tg: Arc<Tg>) {
    {
        let mut expiries = tg.stories.expiries.lock().unwrap();
        for id in held(&tg) {
            if let Some(item) = kept_item(&tg, &id) {
                expiries.insert(id, i64::from(item.expire_date));
            }
        }
    }
    tokio::spawn(async move {
        loop {
            let soonest = tg.stories.expiries.lock().unwrap().values().min().copied();
            match soonest {
                Some(at) => {
                    let wait = Duration::from_secs(u64::try_from(at - now()).unwrap_or(0));
                    tokio::select! {
                        () = tokio::time::sleep(wait) => {}
                        () = tg.stories.expiry_added.notified() => {}
                    }
                }
                None => tg.stories.expiry_added.notified().await,
            }
            let expired = due(&tg.stories.expiries.lock().unwrap(), now());
            for id in expired {
                gone(&tg, &id).await;
            }
        }
    });
}

/// Fetches a story's photo or video to the cache (once), and returns where it is.
pub async fn fetch(tg: &Tg, id: &str) -> Result<String> {
    if let Some(held) = media::held_file(tg, STATUS_CHAT, id) {
        return Ok(held);
    }
    let (poster, number) = parse_id(id).ok_or_else(|| anyhow!("not a story: {id}"))?;
    let client = tg.client()?;
    let fresh = match by_number(tg, client, poster, vec![number]).await {
        Ok(found) => found.into_iter().find_map(|item| match item {
            tl::enums::StoryItem::Item(item) => Some(*item),
            _ => None,
        }),
        Err(e) => {
            warn!("asking for story {id} again: {e}");
            None
        }
    };
    if let Some(item) = &fresh {
        tg.store.set_raw(
            STATUS_CHAT,
            id,
            &tl::enums::StoryItem::from(item.clone()).to_bytes(),
        )?;
    }
    let item = fresh
        .or_else(|| kept_item(tg, id))
        .ok_or_else(|| anyhow!("no such story"))?;
    let kind = kind_of(&item.media).ok_or_else(|| anyhow!("the story has nothing to fetch"))?;
    let found =
        Media::from_raw(item.media).ok_or_else(|| anyhow!("the story has nothing to fetch"))?;
    media::save(tg, client, &found, kind, STATUS_CHAT, id).await
}

/// Their story looked at here: read up to it on Telegram (the poster sees you saw it) and
/// kept as seen.
pub async fn view(tg: &Tg, id: &str) -> Result<()> {
    let post = tg
        .store
        .message(STATUS_CHAT, id)?
        .ok_or_else(|| anyhow!("no such story"))?;
    if post.me || post.status >= status::READ {
        return Ok(());
    }
    let (poster, number) = parse_id(id).ok_or_else(|| anyhow!("not a story: {id}"))?;
    let peer = sync::peer_ref(tg, poster).await?;
    tg.client()?
        .invoke(&tl::functions::stories::ReadStories {
            peer: peer.into(),
            max_id: number,
        })
        .await?;
    read_up_to(tg, poster, number).await;
    Ok(())
}

fn random_id() -> i64 {
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    hasher.finish() as i64
}

/// What a file is, as a story: a photo, or a video of its shape and length.
#[derive(Debug, PartialEq)]
enum Posting {
    Photo,
    Video {
        width: i32,
        height: i32,
        seconds: f64,
    },
}

fn posting(path: &str) -> Result<Posting> {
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

/// A video's width and height (the right way up) and length in seconds, by ffprobe.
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

fn probed_shape(probed: &str) -> Option<(i32, i32, f64)> {
    let (mut width, mut height, mut seconds, mut turned) = (0, 0, 0.0, false);
    for line in probed.lines() {
        match line.split_once('=') {
            Some(("width", v)) => width = v.parse().unwrap_or(0),
            Some(("height", v)) => height = v.parse().unwrap_or(0),
            Some(("duration", v)) => seconds = v.parse().unwrap_or(0.0),
            Some(("rotation", v)) => {
                turned = v
                    .trim()
                    .parse::<f64>()
                    .is_ok_and(|turn| turn.abs().round() as i64 % 180 == 90)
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

fn updates_in(updates: &tl::enums::Updates) -> Vec<&tl::enums::Update> {
    match updates {
        tl::enums::Updates::Updates(all) => all.updates.iter().collect(),
        tl::enums::Updates::Combined(all) => all.updates.iter().collect(),
        tl::enums::Updates::UpdateShort(one) => vec![&one.update],
        _ => Vec::new(),
    }
}

/// The story a post made: its number (by the random id it was sent with), and the story
/// itself when Telegram's answer holds it.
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

/// Posts a photo or a video from disk with a caption, to your contacts. Returns its id.
pub async fn post(tg: &Tg, path: &str, caption: &str) -> Result<String> {
    let file = path.to_string();
    let posting = tokio::task::spawn_blocking(move || posting(&file)).await??;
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

/// Deletes a story of ours, for everyone.
pub async fn delete(tg: &Tg, id: &str) -> Result<()> {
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

/// Whose stories are hidden, by id.
pub fn muted(tg: &Tg) -> Vec<String> {
    tg.store
        .meta(MUTED_KEY)
        .map(|kept| kept.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

fn set_muted(tg: &Tg, posters: &[String]) {
    let mut all = posters.to_vec();
    all.sort();
    all.dedup();
    if let Err(e) = tg.store.set_meta(MUTED_KEY, &all.join("\n")) {
        warn!("keeping the hidden story posters: {e}");
    }
}

/// `poster`'s stories hidden (muted) or shown again, on every device.
pub async fn mute(tg: &Tg, poster: &str, hidden: bool) -> Result<()> {
    let peer = sync::peer_ref(tg, poster).await?;
    tg.client()?
        .invoke(&tl::functions::stories::TogglePeerStoriesHidden {
            peer: peer.into(),
            hidden,
        })
        .await?;
    let mut all = muted(tg);
    all.retain(|one| one != poster);
    if hidden {
        all.push(poster.to_string());
    }
    set_muted(tg, &all);
    Ok(())
}

/// The story a message to `chat` answers, when `reply_to` is one held of that chat's: its
/// poster and number.
pub async fn answered(tg: &Tg, chat: &str, reply_to: &str) -> Option<(PeerRef, i32)> {
    let (poster, number) = parse_id(reply_to)?;
    if poster != chat {
        return None;
    }
    tg.store.message(STATUS_CHAT, reply_to).ok()??;
    Some((sync::peer_ref(tg, poster).await.ok()?, number))
}

/// The line a message answering a story quotes.
fn quote_line(caption: &str) -> String {
    let said = preview(caption);
    if said.is_empty() {
        "Story".to_string()
    } else {
        format!("Story · {said}")
    }
}

/// The line quoted by a message answering `poster`'s story `number`.
pub fn quoted(tg: &Tg, poster: PeerId, number: i32) -> String {
    let id = story_id(&sync::chat_id(poster), number);
    quote_line(
        &tg.store
            .message(STATUS_CHAT, &id)
            .ok()
            .flatten()
            .map(|held| held.text)
            .unwrap_or_default(),
    )
}

/// Sends a text to `to` answering a story (`story`: its poster and number).
pub async fn reply(
    client: &Client,
    to: PeerRef,
    plain: String,
    entities: Vec<tl::enums::MessageEntity>,
    story: (PeerRef, i32),
    preview: bool,
) -> Result<Message> {
    let (poster, number) = story;
    let random_id = random_id();
    let answer = client
        .invoke(&tl::functions::messages::SendMessage {
            no_webpage: !preview,
            silent: false,
            background: false,
            clear_draft: false,
            peer: to.into(),
            reply_to: Some(
                tl::types::InputReplyToStory {
                    peer: poster.into(),
                    story_id: number,
                }
                .into(),
            ),
            message: plain.clone(),
            random_id,
            reply_markup: None,
            entities: (!entities.is_empty()).then(|| entities.clone()),
            schedule_date: None,
            schedule_repeat_period: None,
            send_as: None,
            noforwards: false,
            update_stickersets_order: false,
            invert_media: false,
            quick_reply_shortcut: None,
            effect: None,
            allow_paid_floodskip: false,
            allow_paid_stars: None,
            suggested_post: None,
            rich_message: None,
        })
        .await?;
    let header = tl::types::MessageReplyStoryHeader {
        peer: poster.id.into(),
        story_id: number,
    };
    if let tl::enums::Updates::UpdateShortSentMessage(short) = answer {
        let mut sent = Message::from_raw_short_updates(
            client,
            short,
            InputMessage::new().text(plain).fmt_entities(entities),
            to,
        );
        if let tl::enums::Message::Message(raw) = &mut sent.raw {
            raw.reply_to = Some(header.into());
        }
        return Ok(sent);
    }
    let number = updates_in(&answer)
        .into_iter()
        .find_map(|update| match update {
            tl::enums::Update::MessageId(sent) if sent.random_id == random_id => Some(sent.id),
            _ => None,
        })
        .ok_or_else(|| anyhow!("Telegram didn't say which message it sent"))?;
    let found = client.get_messages_by_id(to, &[number]).await?;
    found
        .into_iter()
        .flatten()
        .next()
        .ok_or_else(|| anyhow!("the answer is gone"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo() -> tl::enums::MessageMedia {
        tl::types::MessageMediaPhoto {
            spoiler: false,
            live_photo: false,
            photo: Some(tl::types::PhotoEmpty { id: 7 }.into()),
            ttl_seconds: None,
            video: None,
        }
        .into()
    }

    fn video() -> tl::enums::MessageMedia {
        let document = tl::types::Document {
            id: 8,
            access_hash: 0,
            file_reference: Vec::new(),
            date: 0,
            mime_type: "video/mp4".into(),
            size: 1000,
            thumbs: None,
            video_thumbs: None,
            dc_id: 4,
            attributes: vec![
                tl::types::DocumentAttributeVideo {
                    round_message: false,
                    supports_streaming: true,
                    nosound: false,
                    duration: 12.0,
                    w: 720,
                    h: 1280,
                    preload_prefix_size: None,
                    video_start_ts: None,
                    video_codec: None,
                }
                .into(),
            ],
        };
        tl::types::MessageMediaDocument {
            nopremium: false,
            spoiler: false,
            video: true,
            round: false,
            voice: false,
            document: Some(document.into()),
            alt_documents: None,
            video_cover: None,
            video_timestamp: None,
            ttl_seconds: None,
        }
        .into()
    }

    fn item(
        id: i32,
        media: tl::enums::MessageMedia,
        caption: Option<&str>,
    ) -> tl::types::StoryItem {
        tl::types::StoryItem {
            pinned: false,
            public: false,
            close_friends: false,
            min: false,
            noforwards: false,
            edited: false,
            contacts: true,
            selected_contacts: false,
            out: false,
            id,
            date: 1_000,
            from_id: None,
            fwd_from: None,
            expire_date: 87_400,
            caption: caption.map(str::to_string),
            entities: None,
            media,
            media_areas: None,
            privacy: None,
            views: None,
            sent_reaction: None,
            albums: None,
            music: None,
        }
    }

    #[test]
    fn ids_name_the_poster_and_the_story() {
        assert_eq!(story_id("12345", 7), "12345:7");
        assert_eq!(parse_id("12345:7"), Some(("12345", 7)));
        assert_eq!(parse_id("-1001234567890:3"), Some(("-1001234567890", 3)));
        assert_eq!(parse_id("12345"), None);
        assert_eq!(parse_id("12345:x"), None);
        assert_eq!(parse_id("someone:3"), None);
    }

    #[test]
    fn a_photo_story_up_to_the_read_mark_is_seen() {
        let story = shape("12345", "999", 4, &item(4, photo(), Some("At the lake"))).unwrap();
        assert_eq!(
            story,
            Story {
                id: "12345:4".into(),
                sender: "12345".into(),
                from_me: false,
                ts: 1_000,
                expires: 87_400,
                kind: "image",
                text: "Photo: At the lake".into(),
                seen: true,
            }
        );
        assert_eq!(story.status(), status::READ);
        let later = shape("12345", "999", 4, &item(5, photo(), None)).unwrap();
        assert!(!later.seen);
        assert_eq!(later.status(), status::SENT);
        assert_eq!(later.text, "Photo");
    }

    #[test]
    fn ours_are_never_unseen_or_seen() {
        let ours = shape("999", "999", 0, &item(2, video(), None)).unwrap();
        assert!(ours.from_me);
        assert!(!ours.seen);
        assert_eq!(ours.kind, "video");
        assert_eq!(ours.sender, "999");
    }

    #[test]
    fn captions_keep_their_styles_as_marks() {
        let mut styled = item(1, photo(), Some("big news"));
        styled.entities = Some(vec![
            tl::types::MessageEntityBold {
                offset: 0,
                length: 3,
            }
            .into(),
        ]);
        assert_eq!(
            shape("1", "2", 0, &styled).unwrap().text,
            "Photo: *big* news"
        );
    }

    #[test]
    fn what_the_strip_cant_show_is_left_out() {
        let unsupported = item(1, tl::enums::MessageMedia::Unsupported, None);
        assert!(shape("1", "2", 0, &unsupported).is_none());
        let no_photo = tl::types::MessageMediaPhoto {
            spoiler: false,
            live_photo: false,
            photo: None,
            ttl_seconds: None,
            video: None,
        };
        assert!(shape("1", "2", 0, &item(1, no_photo.into(), None)).is_none());
    }

    #[test]
    fn a_kept_story_reads_back() {
        let kept = tl::enums::StoryItem::from(item(9, photo(), Some("hi"))).to_bytes();
        let back = decode(&kept).unwrap();
        assert_eq!((back.id, back.caption.as_deref()), (9, Some("hi")));
        assert!(
            decode(
                &tl::enums::StoryItem::Deleted(tl::types::StoryItemDeleted { id: 9 }).to_bytes()
            )
            .is_none()
        );
    }

    #[test]
    fn listed_numbers_include_the_skipped_but_not_the_deleted() {
        let skipped = tl::types::StoryItemSkipped {
            close_friends: false,
            live: false,
            id: 3,
            date: 0,
            expire_date: 0,
        };
        assert_eq!(number_of(&skipped.into()), Some(3));
        assert_eq!(
            number_of(&tl::types::StoryItemDeleted { id: 4 }.into()),
            None
        );
        assert_eq!(number_of(&item(5, photo(), None).into()), Some(5));
    }

    #[test]
    fn stories_expire_on_their_date() {
        let expiries = HashMap::from([("1:1".to_string(), 100), ("1:2".to_string(), 200)]);
        assert_eq!(due(&expiries, 99), Vec::<String>::new());
        assert_eq!(due(&expiries, 150), vec!["1:1".to_string()]);
        let mut both = due(&expiries, 200);
        both.sort();
        assert_eq!(both, ["1:1", "1:2"]);
    }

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
    fn a_story_names_the_file_it_shows() {
        assert_eq!(media_of(&video()), Some(8));
        assert_eq!(media_of(&photo()), None);
    }

    #[test]
    fn answers_quote_the_story() {
        assert_eq!(quote_line(""), "Story");
        assert_eq!(quote_line("At the lake"), "Story · At the lake");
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
        assert_eq!(posting(jpeg.to_str().unwrap()).unwrap(), Posting::Photo);
        let text = dir.join("a.txt");
        std::fs::write(&text, b"hello").unwrap();
        assert!(posting(text.to_str().unwrap()).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
