use std::sync::Arc;

use anyhow::Result;
use log::warn;
use serde_json::Value;

use crate::slack::{self, Sl, people};

use super::keep::keep;

const AFTER_PAGES: usize = 4;

async fn fetch_messages(
    sl: &Sl,
    chat: &str,
    before: Option<&str>,
    after: Option<&str>,
    limit: u32,
) -> Result<Vec<Value>> {
    let api = sl.api()?;
    let limit = limit.to_string();
    let pages = if after.is_some() { AFTER_PAGES } else { 1 };
    let mut messages = Vec::new();
    let mut cursor = String::new();
    for _ in 0..pages {
        let mut form = vec![
            ("channel", chat),
            ("limit", limit.as_str()),
            ("inclusive", "false"),
        ];
        if let Some(before) = before {
            form.push(("latest", before));
        }
        if let Some(after) = after {
            form.push(("oldest", after));
        }
        if !cursor.is_empty() {
            form.push(("cursor", &cursor));
        }
        let page = api.call("conversations.history", &form).await?;
        messages.extend(
            page.get("messages")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        cursor = page
            .pointer("/response_metadata/next_cursor")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if cursor.is_empty() || page.get("has_more").and_then(Value::as_bool) != Some(true) {
            break;
        }
    }
    Ok(messages)
}

fn keep_all(sl: &Sl, chat: &str, messages: &[Value]) -> Vec<String> {
    let mut wanted = Vec::new();
    for message in messages {
        match keep(sl, chat, message, false) {
            Ok(Some((incoming, _))) => {
                wanted.push(incoming.sender.clone());
                wanted.extend(incoming.summary.map(|s| s.repliers).unwrap_or_default());
            }
            Ok(None) => {}
            Err(e) => warn!("keeping a message of {chat}: {e:#}"),
        }
        slack::emoji_wanted(sl, message);
    }
    wanted
}

pub(in crate::slack) async fn history(
    sl: &Arc<Sl>,
    chat: &str,
    before: Option<&str>,
    after: Option<&str>,
    limit: u32,
) -> Result<usize> {
    let messages = fetch_messages(sl, chat, before, after, limit).await?;
    let wanted = keep_all(sl, chat, &messages);
    let sl = Arc::clone(sl);
    tokio::spawn(async move {
        people::want(
            &sl,
            wanted
                .into_iter()
                .filter(|id| id.starts_with(['U', 'W']))
                .collect(),
        )
        .await;
    });
    Ok(messages.len())
}
