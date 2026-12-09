use crate::clock::unix_now;
use crate::lock::lock;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use log::{info, warn};
use serde_json::{Value, json};

use super::api::is_code;
use super::{Sl, people, sync};
use crate::store::{Chat, ChatFacts, ChatInfo};

const PAGES: usize = 5;
const MEMBERS_KEPT_FOR: Duration = Duration::from_mins(10);
const GROUPS_KEPT_FOR: Duration = Duration::from_mins(15);
const GROUPS_AGAIN: Duration = Duration::from_mins(1);
const BROWSED_FOR: Duration = Duration::from_mins(5);
const BROWSE_PAGE: &str = "200";
const DETAILS_MEMBERS: usize = 100;
const NAME_CHARS: usize = 80;

#[derive(Default)]
pub(super) struct Browsed {
    at: Option<Instant>,
    cursor: String,
    channels: Vec<Value>,
}

#[derive(Default)]
pub(super) struct Groups {
    at: Option<Instant>,
    found: Vec<(String, String)>,
    failed: bool,
}

impl Groups {
    pub(super) fn forget(&mut self) {
        self.at = None;
    }
}

async fn member_ids(sl: &Sl, chat: &str, pages: usize) -> Result<Vec<String>> {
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

async fn groups(sl: &Sl) -> Vec<(String, String)> {
    {
        let kept = lock(&sl.groups);
        let kept_for = if kept.failed {
            GROUPS_AGAIN
        } else {
            GROUPS_KEPT_FOR
        };
        if kept.at.is_some_and(|at| at.elapsed() < kept_for) {
            return kept.found.clone();
        }
    }
    let Ok(api) = sl.api() else {
        return Vec::new();
    };
    let (found, failed) = match api
        .call(
            "usergroups.list",
            &[("include_disabled", "false"), ("include_users", "false")],
        )
        .await
    {
        Ok(answer) => (groups_of(&answer), false),
        Err(e) => {
            info!("user groups: {e:#}");
            (Vec::new(), true)
        }
    };
    *lock(&sl.groups) = Groups {
        at: Some(Instant::now()),
        found: found.clone(),
        failed,
    };
    found
}

fn groups_of(answer: &Value) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = answer
        .get("usergroups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|g| g.get("date_delete").and_then(Value::as_i64).unwrap_or(0) == 0)
        .filter_map(|g| {
            let id = g.get("id").and_then(Value::as_str)?;
            let handle = g
                .get("handle")
                .and_then(Value::as_str)
                .filter(|h| !h.is_empty())?;
            Some((id.to_string(), handle.to_string()))
        })
        .collect();
    found.sort_by_key(|(_, handle)| handle.to_lowercase());
    found
}

pub(super) async fn members(sl: &Arc<Sl>, chat: &str) -> Result<Vec<(String, String)>> {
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

fn joinable(channels: &[Value], query: &str) -> Vec<Chat> {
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

pub(super) async fn browse(sl: &Arc<Sl>, query: &str, limit: u32) -> Result<Vec<Chat>> {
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

async fn take(sl: &Arc<Sl>, answer: &Value) -> Result<String> {
    let mut channel = answer
        .get("channel")
        .cloned()
        .ok_or_else(|| anyhow!("Slack didn't say which channel"))?;
    channel["is_member"] = json!(true);
    let id = sync::describe(sl, &channel).ok_or_else(|| anyhow!("Slack's channel is archived"))?;
    sync::apply_prefs(sl);
    if sl.store.chat(&id)?.is_some_and(|chat| chat.ts == 0) {
        sl.store.set_last(&id, unix_now(), "")?;
    }
    lock(&sl.browsed).at = None;
    sl.chat_changed(&id).await;
    Ok(id)
}

pub(super) async fn join(sl: &Arc<Sl>, chat: &str) -> Result<()> {
    let answer = sl
        .api()?
        .call("conversations.join", &[("channel", chat)])
        .await?;
    let id = take(sl, &answer).await?;
    lock(&sl.warm).remove(&id);
    sl.warm(&id);
    Ok(())
}

pub(super) async fn leave(sl: &Arc<Sl>, chat: &str) -> Result<()> {
    let method = match sl.store.kind(chat).as_str() {
        "channel" | "private" => "conversations.leave",
        "dm" | "group-dm" => "conversations.close",
        _ => bail!("this isn't a chat to leave"),
    };
    match sl.api()?.call(method, &[("channel", chat)]).await {
        Ok(_) => {}
        Err(e) if is_code(&e, "last_member") => {
            bail!("you're the last one in it; archive it in Slack instead")
        }
        Err(e) if is_code(&e, "cant_leave_general") => {
            bail!("nobody can leave the workspace's general channel")
        }
        Err(e) => return Err(e),
    }
    sl.store.delete_chat(chat)?;
    sl.notes.forget(chat).await;
    sl.chat_changed(chat).await;
    if let Some(bus) = sl.bus.get() {
        bus.history("").await;
    }
    Ok(())
}

pub(super) fn channel_name(name: &str) -> String {
    let mut out = String::new();
    for c in name
        .trim()
        .trim_start_matches('#')
        .chars()
        .flat_map(char::to_lowercase)
    {
        let c = if c.is_whitespace() || c == '.' {
            '-'
        } else {
            c
        };
        if c.is_alphanumeric() || c == '_' || (c == '-' && !out.ends_with('-')) {
            out.push(c);
        }
    }
    out.trim_matches('-').chars().take(NAME_CHARS).collect()
}

pub(super) async fn create(sl: &Arc<Sl>, name: &str, private: bool, about: &str) -> Result<String> {
    let name = channel_name(name);
    if name.is_empty() {
        bail!("a channel needs a name");
    }
    let api = sl.api()?;
    let made = match api
        .call(
            "conversations.create",
            &[
                ("name", &name),
                ("is_private", if private { "true" } else { "false" }),
            ],
        )
        .await
    {
        Ok(made) => made,
        Err(e) if is_code(&e, "name_taken") => bail!("there's a channel called #{name} already"),
        Err(e) if is_code(&e, "restricted_action") => {
            bail!("this workspace doesn't let you make channels")
        }
        Err(e) => return Err(e),
    };
    let id = take(sl, &made).await?;
    if !about.trim().is_empty()
        && let Err(e) = api
            .call(
                "conversations.setPurpose",
                &[("channel", &id), ("purpose", about.trim())],
            )
            .await
    {
        warn!("the purpose of the new #{name}: {e:#}");
    }
    Ok(id)
}

pub(super) async fn describe(sl: &Arc<Sl>, chat: &str, name: &str, topic: &str) -> Result<()> {
    let api = sl.api()?;
    let info = api.call("conversations.info", &[("channel", chat)]).await?;
    let now = |path: &str| {
        info.pointer(path)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let name = channel_name(name);
    if !name.is_empty() && name != now("/channel/name") {
        let renamed = match api
            .call(
                "conversations.rename",
                &[("channel", chat), ("name", &name)],
            )
            .await
        {
            Ok(renamed) => renamed,
            Err(e) if is_code(&e, "name_taken") => {
                bail!("there's a channel called #{name} already")
            }
            Err(e) => return Err(e),
        };
        let name = renamed
            .pointer("/channel/name")
            .and_then(Value::as_str)
            .unwrap_or(&name);
        sl.store
            .describe_chat(chat, true, ChatFacts::named(Some(name)))?;
    }
    if topic.trim() != now("/channel/topic/value") {
        api.call(
            "conversations.setTopic",
            &[("channel", chat), ("topic", topic.trim())],
        )
        .await?;
    }
    sl.chat_changed(chat).await;
    Ok(())
}

pub(super) async fn change_member(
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

pub(super) async fn info(sl: &Arc<Sl>, chat: &str) -> Result<ChatInfo> {
    let me = sl.me_id();
    let kind = sl.store.kind(chat);
    let name = sl.chat_title(chat);
    let mut info = ChatInfo {
        id: chat.to_string(),
        name,
        group: kind != "dm",
        ..ChatInfo::default()
    };
    let ids: Vec<String> = match kind.as_str() {
        "dm" => {
            describe_person(sl, chat, &mut info);
            return Ok(info);
        }
        "group-dm" => lock(&sl.group_dms)
            .get(chat)
            .map(|(members, _)| members.clone())
            .unwrap_or_default(),
        "channel" | "private" => describe_channel(sl, chat, &mut info).await?,
        _ => bail!("this chat has no details"),
    };
    let ids: Vec<String> = ids.into_iter().take(DETAILS_MEMBERS).collect();
    people::want(sl, ids.clone()).await;
    info.members = ids
        .iter()
        .map(|id| {
            let role = if *id == me { "you" } else { "member" };
            (
                id.clone(),
                sl.person_name(id),
                role.to_string(),
                people::picture(sl, id),
            )
        })
        .collect();
    Ok(info)
}

fn describe_person(sl: &Arc<Sl>, chat: &str, info: &mut ChatInfo) {
    let person = lock(&sl.dm_people).get(chat).cloned().unwrap_or_default();
    let known = sl.people.get(&person);
    info.about = known
        .as_ref()
        .map(|p| p.status_text.clone())
        .unwrap_or_default();
    info.picture = people::picture(sl, &person);
}

async fn describe_channel(sl: &Arc<Sl>, chat: &str, info: &mut ChatInfo) -> Result<Vec<String>> {
    let answer = sl
        .api()?
        .call("conversations.info", &[("channel", chat)])
        .await?;
    let channel = &answer["channel"];
    info.about = channel
        .pointer("/topic/value")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    info.created = channel.get("created").and_then(Value::as_i64).unwrap_or(0);
    info.creator = channel
        .get("creator")
        .and_then(Value::as_str)
        .map(|id| sl.person_name(id))
        .unwrap_or_default();
    member_ids(sl, chat, 1).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_as_slack_takes_them() {
        assert_eq!(channel_name("  #Design Team. Q4 "), "design-team-q4");
        assert_eq!(channel_name("a -- b!?"), "a-b");
        assert_eq!(channel_name("ünïcode_ok"), "ünïcode_ok");
        assert_eq!(channel_name(&"x".repeat(100)).len(), NAME_CHARS);
        assert_eq!(channel_name("!!!"), "");
    }

    #[test]
    fn browsing_lists_the_channels_you_could_join() {
        let page = json!([
            {"id": "C1", "name": "social", "is_member": true, "num_members": 2, "purpose": {"value": "fun"}},
            {"id": "C2", "name": "design", "is_member": false, "num_members": 7, "created": 5, "purpose": {"value": "Pixels and type"}},
            {"id": "C3", "name": "random", "num_members": 30, "purpose": {"value": ""}},
            {"id": "C4", "name": "old", "is_archived": true},
        ]);
        let page = page.as_array().unwrap();
        let ids = |found: Vec<Chat>| found.into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids(joinable(page, "")), ["C2", "C3"]);
        assert_eq!(ids(joinable(page, "#PIXEL")), ["C2"]);
        let design = joinable(page, "des").remove(0);
        assert_eq!(
            (
                design.name.as_str(),
                design.about.as_str(),
                design.members,
                design.ts,
                design.kind.as_str()
            ),
            ("design", "Pixels and type", 7, 5, "channel")
        );
    }

    #[test]
    fn user_groups_by_handle() {
        let answer = json!({"ok": true, "usergroups": [
            {"id": "S2", "handle": "Eng", "name": "Engineering", "date_delete": 0},
            {"id": "S1", "handle": "design", "date_delete": 0},
            {"id": "S3", "handle": "gone", "date_delete": 1_700_000_000},
            {"id": "S4", "handle": ""},
        ]});
        assert_eq!(
            groups_of(&answer),
            [
                ("S1".to_string(), "design".to_string()),
                ("S2".to_string(), "Eng".to_string())
            ]
        );
    }
}
