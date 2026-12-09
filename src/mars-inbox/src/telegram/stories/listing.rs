use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::Result;
use grammers_client::Client;
use grammers_session::types::PeerId;
use grammers_tl_types as tl;
use log::{info, warn};

use super::held::{gone, held_ids, keep};
use super::muted::{muted, set_muted};
use super::story::{number_of, shape, story_id};
use crate::lock::lock;
use crate::store::STATUS_CHAT;
use crate::telegram::{Tg, sync};

const REFRESH_AFTER: Duration = Duration::from_mins(10);
const RETRY_AFTER: Duration = Duration::from_mins(1);

#[derive(Default)]
struct Listing {
    listed: HashSet<String>,
    changed: Vec<String>,
    hidden: Vec<String>,
    shown: Vec<String>,
}

impl Listing {
    fn take(&mut self, listed: Vec<String>, changed: Vec<String>) {
        self.listed.extend(listed);
        self.changed.extend(changed);
    }
}

pub(super) async fn by_number(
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

async fn list_posters(
    tg: &Tg,
    client: &Client,
    hidden_ones: bool,
    found: &mut Listing,
) -> Result<()> {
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
            return Ok(());
        };
        let names = sync::remember_peers(tg, client, all.users, all.chats).await;
        for stories in all.peer_stories {
            let (poster, ids, news) = take_poster(tg, client, stories, &names).await;
            found.take(ids, news);
            if hidden_ones {
                found.hidden.push(poster);
            } else {
                found.shown.push(poster);
            }
        }
        if !all.has_more {
            return Ok(());
        }
        state = Some(all.state);
    }
}

async fn list_ours(tg: &Tg, client: &Client, found: &mut Listing) -> Result<()> {
    let tl::enums::stories::PeerStories::Stories(ours) = client
        .invoke(&tl::functions::stories::GetPeerStories {
            peer: tl::enums::InputPeer::PeerSelf,
        })
        .await?;
    let names = sync::remember_peers(tg, client, ours.users, ours.chats).await;
    let (_, ids, news) = take_poster(tg, client, ours.stories, &names).await;
    found.take(ids, news);
    Ok(())
}

fn remember_hidden(tg: &Tg, found: &Listing) {
    let mut now_muted = muted(tg);
    now_muted.retain(|poster| !found.shown.contains(poster));
    now_muted.extend(found.hidden.iter().cloned());
    set_muted(tg, &now_muted);
}

async fn list(tg: &Tg) -> Result<()> {
    let client = tg.client()?;
    let before = held_ids(tg);
    let mut found = Listing::default();
    for hidden_ones in [false, true] {
        list_posters(tg, client, hidden_ones, &mut found).await?;
    }
    list_ours(tg, client, &mut found).await?;

    remember_hidden(tg, &found);
    for id in &found.changed {
        tg.announce_message(STATUS_CHAT, id).await;
    }
    let mut dropped = 0;
    for id in before.into_iter().filter(|id| !found.listed.contains(id)) {
        gone(tg, &id).await;
        dropped += 1;
    }
    *lock(&tg.stories.listed_at) = Some(Instant::now());
    info!(
        "stories: {} listed, {} new or changed, {dropped} gone",
        found.listed.len(),
        found.changed.len()
    );
    Ok(())
}

pub(in crate::telegram) fn list_if_old(tg: &Arc<Tg>) {
    let recent = lock(&tg.stories.listed_at).is_some_and(|at| at.elapsed() < REFRESH_AFTER);
    if recent || tg.stories.listing.swap(true, Ordering::SeqCst) {
        return;
    }
    let tg = Arc::clone(tg);
    tokio::spawn(async move {
        if let Err(e) = list(&tg).await {
            warn!("listing stories: {e}");
            *lock(&tg.stories.listed_at) =
                Instant::now().checked_sub(REFRESH_AFTER.saturating_sub(RETRY_AFTER));
        }
        tg.stories.listing.store(false, Ordering::SeqCst);
    });
}
