use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use serde_json::Value;

use super::groups::groups;
use crate::lock::lock;
use crate::slack::api::is_code;
use crate::slack::{Sl, people};

const PAGES: usize = 5;
const MEMBERS_KEPT_FOR: Duration = Duration::from_mins(10);

pub(super) async fn member_ids(sl: &Sl, chat: &str, pages: usize) -> Result<Vec<String>> {
    let api = sl.api()?;
    let mut ids = Vec::new();
    let mut cursor = String::new();
    for _ in 0..pages {
        let mut form = vec![("channel", chat), ("limit", "200")];
        if !cursor.is_empty() {
            form.push(("cursor", &cursor));
        }
        let page = api.call("conversations.members", &form).await?;
        ids.extend(
            page.get("members")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string),
        );
        cursor = page
            .pointer("/response_metadata/next_cursor")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if cursor.is_empty() {
            break;
        }
    }
    Ok(ids)
}

pub(crate) async fn members(sl: &Arc<Sl>, chat: &str) -> Result<Vec<(String, String)>> {
    if let Some((at, kept)) = lock(&sl.members).get(chat)
        && at.elapsed() < MEMBERS_KEPT_FOR
    {
        return Ok(kept.clone());
    }
    let kind = sl.store.kind(chat);
    let me = sl.me_id();
    let ids: Vec<String> = if kind == "dm" {
        lock(&sl.dm_people).get(chat).cloned().into_iter().collect()
    } else {
        member_ids(sl, chat, PAGES).await?
    };
    people::want(sl, ids.clone()).await;
    let mut named: Vec<(String, String)> = ids
        .into_iter()
        .filter(|id| *id != me)
        .filter(|id| sl.people.get(id).is_none_or(|p| !p.deleted))
        .map(|id| {
            let name = sl.person_name(&id);
            (id, name)
        })
        .collect();
    named.sort_by_key(|(_, name)| name.to_lowercase());
    if matches!(kind.as_str(), "channel" | "private") {
        let mut first = vec![
            ("!here".to_string(), "here".to_string()),
            ("!channel".to_string(), "channel".to_string()),
        ];
        first.extend(groups(sl).await);
        first.append(&mut named);
        named = first;
    }
    lock(&sl.members).insert(chat.to_string(), (Instant::now(), named.clone()));
    Ok(named)
}

pub(crate) async fn change_member(
    sl: &Arc<Sl>,
    chat: &str,
    person: &str,
    what: &str,
) -> Result<()> {
    if what != "add" {
        bail!("Slack's members can only be added from here");
    }
    match sl
        .api()?
        .call(
            "conversations.invite",
            &[("channel", chat), ("users", person)],
        )
        .await
    {
        Ok(_) => {}
        Err(e) if is_code(&e, "already_in_channel") => {}
        Err(e) => return Err(e),
    }
    lock(&sl.members).remove(chat);
    Ok(())
}
