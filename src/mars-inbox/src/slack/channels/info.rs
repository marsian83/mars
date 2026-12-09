use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::Value;

use super::members::member_ids;
use crate::lock::lock;
use crate::slack::{Sl, people};
use crate::store::ChatInfo;

const DETAILS_MEMBERS: usize = 100;

pub(crate) async fn info(sl: &Arc<Sl>, chat: &str) -> Result<ChatInfo> {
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
