use crate::clock::unix_now;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::Result;
use grammers_tl_types::{self as tl, Serializable};
use tokio::sync::Notify;

use super::story::{Story, decode, media_of};
use crate::lock::lock;
use crate::store::{self, STATUS_CHAT, Shown};
use crate::telegram::{Tg, media};

const HELD_AT_MOST: u32 = 5000;

#[derive(Default)]
pub(in crate::telegram) struct Stories {
    pub(super) listed_at: Mutex<Option<Instant>>,
    pub(super) listing: AtomicBool,
    expiries: Mutex<HashMap<String, i64>>,
    expiry_added: Notify,
}

pub(super) fn keep(
    tg: &Tg,
    story: &Story,
    item: &tl::enums::StoryItem,
    name: &str,
) -> Result<bool> {
    let raw = item.to_bytes();
    lock(&tg.stories.expiries).insert(story.id.clone(), story.expires);
    tg.stories.expiry_added.notify_one();
    let added = tg.store.add_message(
        store::Message {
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
    update_held(tg, story, item, &raw)
}

fn update_held(tg: &Tg, story: &Story, item: &tl::enums::StoryItem, raw: &[u8]) -> Result<bool> {
    let held = tg
        .store
        .raw(STATUS_CHAT, &story.id)?
        .and_then(|(raw, _)| raw);
    let mut changed = held.as_deref() != Some(raw);
    if let tl::enums::StoryItem::Item(new) = item
        && let Some(old) = held.as_deref().and_then(decode)
        && media_of(&old.media) != media_of(&new.media)
    {
        media::forget(tg, STATUS_CHAT, &story.id);
    }
    tg.store.set_raw(STATUS_CHAT, &story.id, raw)?;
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

pub(super) async fn gone(tg: &Tg, id: &str) {
    lock(&tg.stories.expiries).remove(id);
    if tg.store.delete_message(STATUS_CHAT, id).unwrap_or(false)
        && let Some(bus) = tg.bus.get()
    {
        bus.deleted(STATUS_CHAT, id).await;
    }
}

pub(super) fn held_ids(tg: &Tg) -> Vec<String> {
    tg.store
        .messages(STATUS_CHAT, 0, HELD_AT_MOST)
        .map(|rows| rows.into_iter().map(|shown| shown.id).collect())
        .unwrap_or_default()
}

pub(super) fn stored_item(tg: &Tg, id: &str) -> Option<tl::types::StoryItem> {
    decode(&tg.store.raw(STATUS_CHAT, id).ok()??.0?)
}

pub(in crate::telegram) fn dress(tg: &Tg, shown: &mut Shown) {
    let Some(item) = stored_item(tg, &shown.id) else {
        return;
    };
    media::dress_media(tg, STATUS_CHAT, shown, &item.media);
    if shown.me
        && let Some(tl::enums::StoryViews::Views(views)) = &item.views
    {
        shown.views = u32::try_from(views.views_count).unwrap_or(0);
    }
}

fn due(expiries: &HashMap<String, i64>, now: i64) -> Vec<String> {
    expiries
        .iter()
        .filter(|(_, at)| **at <= now)
        .map(|(id, _)| id.clone())
        .collect()
}

pub(in crate::telegram) fn sweep(tg: Arc<Tg>) {
    {
        let mut expiries = lock(&tg.stories.expiries);
        for id in held_ids(&tg) {
            if let Some(item) = stored_item(&tg, &id) {
                expiries.insert(id, i64::from(item.expire_date));
            }
        }
    }
    tokio::spawn(async move {
        loop {
            wait_for_expiry(&tg).await;
            let expired = due(&lock(&tg.stories.expiries), unix_now());
            for id in expired {
                gone(&tg, &id).await;
            }
        }
    });
}

async fn wait_for_expiry(tg: &Tg) {
    let soonest = lock(&tg.stories.expiries).values().min().copied();
    match soonest {
        Some(at) => {
            let wait = Duration::from_secs(u64::try_from(at - unix_now()).unwrap_or(0));
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = tg.stories.expiry_added.notified() => {}
            }
        }
        None => tg.stories.expiry_added.notified().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stories_expire_on_their_date() {
        let expiries = HashMap::from([("1:1".to_string(), 100), ("1:2".to_string(), 200)]);
        assert_eq!(due(&expiries, 99), Vec::<String>::new());
        assert_eq!(due(&expiries, 150), vec!["1:1".to_string()]);
        let mut both = due(&expiries, 200);
        both.sort();
        assert_eq!(both, ["1:1", "1:2"]);
    }
}
