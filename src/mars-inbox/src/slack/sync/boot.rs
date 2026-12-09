use crate::clock::unix_now;
use std::collections::HashSet;
use std::sync::Arc;

use anyhow::Result;
use log::{info, warn};
use serde_json::{Value, json};

use crate::lock::lock;
use crate::slack::api::Unavailable;
use crate::slack::notes::Prefs;
use crate::slack::{Sl, me, orgs, people, pins, replies, scheduled};

use super::counts::{Count, counts};
use super::custom_emoji::emoji;
use super::describe::describe;
use super::history::history;
use super::prefs::apply_prefs;
use super::sections::load_sections;
use super::{ACTIVITY, listed_elsewhere};
use crate::clock::whole_secs;
use std::time::Duration;

const WARM_CHATS: usize = 15;
const WARM_PAGE: u32 = 30;
const CONVERSATION_PAGES: usize = 5;
const ACTIVITY_KEPT: Duration = Duration::from_hours(30 * 24);

pub(in crate::slack) async fn boot(sl: &Arc<Sl>) -> Result<()> {
    let api = sl.api()?;
    listed_elsewhere(sl)?;
    orgs::load(sl);
    let booted = api
        .call(
            "client.userBoot",
            &[
                ("_x_reason", "initial-data"),
                ("version_all_channels", "false"),
                ("omit_channels", "false"),
                ("include_min_version_bump_check", "0"),
            ],
        )
        .await;
    let own_dnd = match booted {
        Ok(boot) => take_user_boot(sl, &boot).await,
        Err(e) if e.is::<Unavailable>() => {
            plain_boot(sl).await?;
            None
        }
        Err(e) => return Err(e),
    };
    apply_prefs(sl);
    let wanted = people_to_know(sl);
    let unread = unread_counts(sl).await;
    load_workspace(sl, wanted, own_dnd.as_ref()).await;
    warm_chats(sl, &unread).await;
    Ok(())
}

async fn take_user_boot(sl: &Arc<Sl>, boot: &Value) -> Option<Value> {
    take_self(sl, boot);
    let own_dnd = boot.get("dnd").filter(|dnd| dnd.is_object()).cloned();
    if let Some((id, person)) = boot
        .get("self")
        .and_then(|me| people::person_of(me, unix_now()))
    {
        people::learn(sl, &id, person).await;
    }
    let open: HashSet<String> = boot
        .get("is_open")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    let mut conversations: Vec<Value> = boot
        .get("channels")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    conversations.extend(
        boot.get("ims")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    );
    take_chats(sl, &conversations, &open);
    own_dnd
}

fn people_to_know(sl: &Sl) -> Vec<String> {
    let mut wanted: Vec<String> = vec![sl.me_id()];
    wanted.extend(lock(&sl.dm_people).values().cloned());
    wanted.extend(
        lock(&sl.group_dms)
            .values()
            .flat_map(|(members, _)| members.clone()),
    );
    wanted
}

async fn unread_counts(sl: &Sl) -> Vec<Count> {
    match counts(sl).await {
        Ok(counted) => counted,
        Err(e) => {
            warn!("unread counts: {e:#}");
            Vec::new()
        }
    }
}

async fn load_workspace(sl: &Arc<Sl>, wanted: Vec<String>, own_dnd: Option<&Value>) {
    if let Err(e) = load_sections(sl).await {
        info!("sidebar sections: {e:#}");
    }
    if let Err(e) = emoji(sl).await {
        warn!("the workspace's emoji: {e:#}");
    }
    if let Err(e) = replies::followed(sl).await {
        info!("followed replies: {e:#}");
    }
    if let Err(e) = scheduled::refresh(sl).await {
        info!("scheduled messages: {e:#}");
    }
    pins::load_saved(sl).await;
    people::want(sl, wanted).await;
    me::load(sl, own_dnd).await;
    forget_old_activity(sl);
}

async fn warm_chats(sl: &Arc<Sl>, unread: &[Count]) {
    let known = |id: &str| sl.store.chat(id).ok().flatten().is_some();
    for count in unread
        .iter()
        .filter(|c| c.has_unreads && known(&c.id))
        .take(WARM_CHATS)
    {
        match history(sl, &count.id, None, None, WARM_PAGE).await {
            Ok(_) => {
                lock(&sl.warm).insert(count.id.clone());
            }
            Err(e) => warn!("{}'s newest messages: {e:#}", count.id),
        }
    }
}

async fn plain_boot(sl: &Arc<Sl>) -> Result<()> {
    let api = sl.api()?;
    if let Ok(prefs) = api.call("users.prefs.get", &[]).await
        && let Some(prefs) = prefs.get("prefs")
    {
        take_self(sl, &json!({"prefs": prefs}));
    }
    let mut conversations = Vec::new();
    let mut cursor = String::new();
    for _ in 0..CONVERSATION_PAGES {
        let mut form = vec![
            ("types", "public_channel,private_channel,mpim,im"),
            ("exclude_archived", "true"),
            ("limit", "200"),
        ];
        if !cursor.is_empty() {
            form.push(("cursor", &cursor));
        }
        let page = api.call("users.conversations", &form).await?;
        conversations.extend(
            page.get("channels")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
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
    take_chats(sl, &conversations, &HashSet::new());
    Ok(())
}

fn take_self(sl: &Sl, boot: &Value) {
    if let Some((id, person)) = boot.get("self").and_then(|me| people::person_of(me, 0)) {
        sl.store.set_person(&id, Some(&person.name), None).ok();
    }
    if let Some(groups) = boot.pointer("/subteams/self").and_then(Value::as_array) {
        *lock(&sl.my_groups) = groups
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }
    if let Some(prefs) = boot.get("prefs") {
        let text = |key: &str| {
            prefs
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let (all, muted) = (text("all_notifications_prefs"), text("muted_channels"));
        *lock(&sl.prefs) = Prefs::parse(&all, &muted);
        *lock(&sl.prefs_text) = (all, muted);
    }
}

fn take_chats(sl: &Sl, conversations: &[Value], open: &HashSet<String>) {
    for conversation in conversations {
        let is_open = conversation.get("is_open").and_then(Value::as_bool);
        let id = conversation
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let is_im = conversation.get("is_im").and_then(Value::as_bool) == Some(true);
        if is_im && is_open == Some(false) && !open.contains(id) {
            continue;
        }
        describe(sl, conversation);
    }
}

fn forget_old_activity(sl: &Sl) {
    let month_ago = unix_now() - whole_secs(ACTIVITY_KEPT);
    if let Err(e) = sl.store.forget_before(ACTIVITY, month_ago) {
        warn!("forgetting old activity: {e}");
    }
}
