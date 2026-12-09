use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::Value;

use crate::lock::lock;
use crate::slack::Sl;
use crate::store::Chat;

const BROWSED_FOR: Duration = Duration::from_mins(5);
const BROWSE_PAGE: &str = "200";

#[derive(Default)]
pub(crate) struct Browsed {
    pub(super) at: Option<Instant>,
    cursor: String,
    channels: Vec<Value>,
}

fn browsed_chat(channel: &Value) -> Option<Chat> {
    let text = |path: &str| {
        channel
            .pointer(path)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let id = text("/id");
    (!id.is_empty()).then(|| Chat {
        id,
        name: text("/name"),
        group: true,
        kind: "channel".into(),
        about: text("/purpose/value"),
        members: u32::try_from(
            channel
                .get("num_members")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        )
        .unwrap_or(u32::MAX),
        ts: channel.get("created").and_then(Value::as_i64).unwrap_or(0),
        ..Chat::default()
    })
}

pub(super) fn joinable(channels: &[Value], query: &str) -> Vec<Chat> {
    let query = query.trim().trim_start_matches('#').to_lowercase();
    channels
        .iter()
        .filter(|c| c.get("is_member").and_then(Value::as_bool) != Some(true))
        .filter(|c| c.get("is_archived").and_then(Value::as_bool) != Some(true))
        .filter_map(browsed_chat)
        .filter(|chat| {
            query.is_empty()
                || chat.name.to_lowercase().contains(&query)
                || chat.about.to_lowercase().contains(&query)
        })
        .collect()
}

pub(crate) async fn browse(sl: &Arc<Sl>, query: &str, limit: u32) -> Result<Vec<Chat>> {
    let (fresh, cursor, mut found) = {
        let browsed = lock(&sl.browsed);
        let fresh = browsed.at.is_some_and(|at| at.elapsed() < BROWSED_FOR);
        (
            fresh,
            browsed.cursor.clone(),
            if fresh {
                joinable(&browsed.channels, query)
            } else {
                Vec::new()
            },
        )
    };
    let more = !fresh || (found.len() < limit as usize && !cursor.is_empty());
    if more {
        let mut form = vec![
            ("types", "public_channel"),
            ("exclude_archived", "true"),
            ("limit", BROWSE_PAGE),
        ];
        if fresh {
            form.push(("cursor", &cursor));
        }
        let page = sl.api()?.call("conversations.list", &form).await?;
        let channels = page
            .get("channels")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let next = page
            .pointer("/response_metadata/next_cursor")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let mut browsed = lock(&sl.browsed);
        if !fresh {
            *browsed = Browsed {
                at: Some(Instant::now()),
                ..Browsed::default()
            };
        }
        if !fresh || browsed.cursor == cursor {
            browsed.channels.extend(channels);
            browsed.cursor = next;
        }
        found = joinable(&browsed.channels, query);
    }
    found.sort_by_key(|chat| std::cmp::Reverse(chat.members));
    found.truncate(limit as usize);
    Ok(found)
}
