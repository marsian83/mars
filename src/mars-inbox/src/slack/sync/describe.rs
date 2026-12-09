use anyhow::Result;
use log::warn;
use serde_json::Value;

use crate::lock::lock;
use crate::slack::{Sl, orgs};
use crate::store::{Chat, ChatFacts};

pub(super) fn bump(sl: &Sl, chat: &Chat, ts: i64) {
    if chat.ts < ts
        && let Err(e) = sl.store.set_last(&chat.id, ts, &chat.last)
    {
        warn!("{}: {e}", chat.id);
    }
}

fn flag(conversation: &Value, key: &str) -> Option<bool> {
    conversation.get(key).and_then(Value::as_bool)
}

fn kind_of(conversation: &Value, is_im: bool, is_mpim: bool) -> &'static str {
    if is_im {
        "dm"
    } else if is_mpim {
        "group-dm"
    } else if flag(conversation, "is_private") == Some(true)
        || flag(conversation, "is_group") == Some(true)
    {
        "private"
    } else {
        "channel"
    }
}

pub(in crate::slack) fn describe(sl: &Sl, conversation: &Value) -> Option<String> {
    let id = conversation.get("id").and_then(Value::as_str)?.to_string();
    let user = conversation
        .get("user")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let is_im =
        flag(conversation, "is_im") == Some(true) || (id.starts_with('D') && !user.is_empty());
    let is_mpim = flag(conversation, "is_mpim") == Some(true);
    if flag(conversation, "is_archived") == Some(true)
        || (!is_im && !is_mpim && flag(conversation, "is_member") == Some(false))
    {
        if sl.store.chat(&id).ok().flatten().is_some() {
            sl.store.delete_chat(&id).ok();
        }
        return None;
    }
    let described = Described {
        conversation,
        id: &id,
        user,
        kind: kind_of(conversation, is_im, is_mpim),
        is_im,
        is_mpim,
    };
    if let Err(e) = keep_conversation(sl, &described) {
        warn!("keeping chat {id}: {e:#}");
    }
    Some(id)
}

struct Described<'a> {
    conversation: &'a Value,
    id: &'a str,
    user: &'a str,
    kind: &'static str,
    is_im: bool,
    is_mpim: bool,
}

fn keep_conversation(sl: &Sl, described: &Described) -> Result<()> {
    let Described {
        conversation,
        id,
        user,
        kind,
        is_im,
        is_mpim,
    } = *described;
    let name = conversation
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    sl.store.describe_chat(
        id,
        kind != "dm",
        ChatFacts::named((kind != "dm").then_some(name)),
    )?;
    sl.store.set_kind(id, kind, false)?;
    if let Some(n) = conversation.get("num_members").and_then(Value::as_u64) {
        let members = u32::try_from(n).unwrap_or(u32::MAX);
        sl.store.set_details(id, None, None, Some(members))?;
    }
    let ours = sl.store.meta("team").unwrap_or_default();
    if let Some(team) = orgs::shared_with(conversation, &ours) {
        lock(&sl.shared_with).insert(id.to_string(), team);
    }
    if is_im {
        keep_direct_message(sl, id, user)?;
    }
    if is_mpim {
        keep_group_dm(sl, conversation, id, name);
    }
    bump_to_conversation_times(sl, conversation, id);
    Ok(())
}

fn keep_direct_message(sl: &Sl, id: &str, user: &str) -> Result<()> {
    sl.store.set_details(id, Some(user), None, None)?;
    lock(&sl.dm_people).insert(id.to_string(), user.to_string());
    match sl.people.name(user) {
        Some(name) => sl.store.set_person(id, Some(&name), None)?,
        None if user == "USLACKBOT" => sl.store.set_person(id, Some("Slackbot"), None)?,
        None => {}
    }
    Ok(())
}

fn keep_group_dm(sl: &Sl, conversation: &Value, id: &str, name: &str) {
    let members: Vec<String> = conversation
        .get("members")
        .and_then(Value::as_array)
        .map(|m| {
            m.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    lock(&sl.group_dms).insert(id.to_string(), (members, name.to_string()));
    name_group_dm(sl, id);
}

fn bump_to_conversation_times(sl: &Sl, conversation: &Value, id: &str) {
    let Ok(Some(chat)) = sl.store.chat(id) else {
        return;
    };
    let created = conversation
        .get("created")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let updated = conversation
        .get("updated")
        .and_then(Value::as_i64)
        .map_or(0, |ms| ms / 1000);
    bump(sl, &chat, created.max(updated).max(1));
}

pub(in crate::slack) fn name_group_dm(sl: &Sl, chat: &str) {
    let Some((members, slack_name)) = lock(&sl.group_dms).get(chat).cloned() else {
        return;
    };
    let me = sl.me_id();
    let firsts: Vec<String> = members
        .iter()
        .filter(|id| **id != me)
        .filter_map(|id| sl.people.get(id).map(|p| p.first_name().to_string()))
        .collect();
    let name = if !firsts.is_empty() && firsts.len() + 1 >= members.len() {
        firsts.join(", ")
    } else {
        let my_handle = sl
            .people
            .get(&me)
            .map(|p| p.name.to_lowercase())
            .unwrap_or_default();
        let handles = slack_name.trim_start_matches("mpdm-");
        let handles = handles.rsplit_once('-').map_or(handles, |(rest, _)| rest);
        handles
            .split("--")
            .filter(|h| !h.is_empty() && h.to_lowercase() != my_handle)
            .collect::<Vec<_>>()
            .join(", ")
    };
    if !name.is_empty() {
        sl.store
            .describe_chat(chat, true, ChatFacts::named(Some(&name)))
            .ok();
    }
}
