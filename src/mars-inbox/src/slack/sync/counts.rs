use std::sync::Arc;

use anyhow::Result;
use log::{info, warn};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::lock::lock;
use crate::slack::{Sl, me, replies, scheduled};

use super::describe::bump;
use super::history::history;
use super::times::{later, seconds, ts_key};
use crate::store::ChatFacts;

const CATCH_UP_CHATS: usize = 20;
const CATCH_UP_PAGE: u32 = 50;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Count {
    pub id: String,
    pub last_read: String,
    pub latest: String,
    #[serde(rename = "mention_count")]
    pub mentions: u32,
    pub has_unreads: bool,
}

pub(super) async fn counts(sl: &Sl) -> Result<Vec<Count>> {
    let api = sl.api()?;
    let answer = api
        .call(
            "client.counts",
            &[
                ("thread_counts_by_channel", "true"),
                ("org_wide_aware", "true"),
                ("include_file_channels", "true"),
            ],
        )
        .await?;
    let mut found: Vec<Count> = ["channels", "mpims", "ims"]
        .iter()
        .flat_map(|key| {
            answer
                .get(*key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|c| serde_json::from_value(c).ok())
        .collect();
    found.sort_by_key(|count| std::cmp::Reverse(ts_key(&count.latest)));
    for count in &found {
        apply_count(sl, count);
    }
    Ok(found)
}

fn apply_count(sl: &Sl, count: &Count) {
    lock(&sl.marks).insert(
        count.id.clone(),
        (count.last_read.clone(), count.latest.clone()),
    );
    let Ok(Some(chat)) = sl.store.chat(&count.id) else {
        return;
    };
    bump(sl, &chat, seconds(&count.latest));
    let kind = sl.store.kind(&count.id);
    let done = if count.has_unreads {
        let unread = count.mentions.max(1);
        sl.store
            .describe_chat(&count.id, kind != "dm", ChatFacts::unread(unread))
            .and_then(|()| {
                let named = count.mentions > 0 && matches!(kind.as_str(), "channel" | "private");
                sl.store
                    .set_mention(&count.id, named && !lock(&sl.prefs).muted(&count.id))
            })
    } else {
        sl.store.set_read(&count.id)
    };
    if let Err(e) = done {
        warn!("{}: {e}", count.id);
    }
}

pub(in crate::slack) async fn catch_up(sl: &Arc<Sl>) -> Result<()> {
    let counted = counts(sl).await?;
    let mut moved: Vec<&Count> = counted
        .iter()
        .filter(|count| match sl.store.newest(&count.id) {
            Some((newest, _)) => later(&count.latest, &newest),
            None => false,
        })
        .collect();
    moved.truncate(CATCH_UP_CHATS);
    for count in moved {
        let newest = sl.store.newest(&count.id).map(|(id, _)| id);
        if let Err(e) = history(sl, &count.id, None, newest.as_deref(), CATCH_UP_PAGE).await {
            warn!("catching up {}: {e:#}", count.id);
        }
        apply_count(sl, count);
    }
    for count in counted.iter().skip(CATCH_UP_CHATS) {
        lock(&sl.warm).remove(&count.id);
    }
    if let Err(e) = replies::followed(sl).await {
        info!("followed replies: {e:#}");
    }
    if let Err(e) = scheduled::refresh(sl).await {
        info!("scheduled messages: {e:#}");
    }
    me::load(sl, None).await;
    if let Some(bus) = sl.bus.get() {
        bus.history("").await;
    }
    Ok(())
}
