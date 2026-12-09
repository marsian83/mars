//! What the socket says, into the store and onto the bus: messages new, changed and
//! deleted, replies, reactions, read marks from elsewhere, typing (only for what's on
//! screen), people, their availability and settings changing. An event type not handled
//! here is logged once.

use std::sync::Arc;
use std::time::Duration;

use log::{debug, warn};
use serde_json::{Value, json};

use super::notes::{self, Naming};
use super::sync::{self, ACTIVITY, Incoming};
use super::{Sl, availability, huddles, people, pins, reactions, replies, text};
use crate::store::{Message, status};

/// How long someone shows as typing after Slack last said so.
pub const TYPING_FOR: Duration = Duration::from_secs(6);

/// Types seen and deliberately not acted on (what later work will read, and noise).
const PASSED: [&str; 18] = [
    "huddle_invite",
    "huddle_invite_cancel",
    "desktop_notification",
    "mobile_in_app_notification",
    "badge_counts_updated",
    "member_joined_channel",
    "member_left_channel",
    "file_shared",
    "file_public",
    "file_created",
    "file_change",
    "file_deleted",
    "commands_changed",
    "bot_added",
    "bot_changed",
    "channel_created",
    "channel_history_changed",
    "channel_updated",
];

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub async fn on_event(sl: &Arc<Sl>, event: &Value) {
    let kind = text_of(event, "type");
    match kind {
        "message" => on_message_event(sl, event).await,
        "reaction_added" | "reaction_removed" => {
            on_reaction(sl, event, kind == "reaction_added").await
        }
        "channel_marked" | "im_marked" | "group_marked" | "mpim_marked" => {
            on_marked(sl, event).await
        }
        "thread_marked" => replies::on_subscription(sl, &event["subscription"], None).await,
        "thread_subscribed" => {
            replies::on_subscription(sl, &event["subscription"], Some(true)).await
        }
        "thread_unsubscribed" => {
            replies::on_subscription(sl, &event["subscription"], Some(false)).await
        }
        "user_typing" => on_typing(sl, event).await,
        "sh_room_join" | "sh_room_leave" | "sh_room_update" => {
            for chat in huddles::from_event(sl, event) {
                sl.chat_changed(&chat).await;
            }
        }
        "pin_added" | "pin_removed" => pins::on_pin(sl, event, kind == "pin_added"),
        "star_added" | "star_removed" => on_star(sl, event, kind == "star_added").await,
        "subteam_created" | "subteam_updated" | "subteam_members_changed" => {
            sl.groups.lock().unwrap().forget()
        }
        "presence_change" => availability::on_presence(sl, event).await,
        "manual_presence_change" => availability::on_manual_presence(sl, event).await,
        "dnd_updated" | "dnd_updated_user" => availability::on_dnd(sl, event).await,
        "user_change" | "user_profile_changed" | "user_status_changed" | "user_huddle_changed" => {
            if let Some(user) = event.get("user")
                && let Some((id, told)) = people::person_of(user, super::now())
            {
                match sl.people.get(&id) {
                    Some(was) => people::learn(sl, &id, people::merged(&was, user, told)).await,
                    None if told.name != id => people::learn(sl, &id, told).await,
                    None => {}
                }
            }
        }
        "user_invalidated" => {
            if let Some(id) = event.pointer("/user/id").and_then(Value::as_str) {
                sl.people.stale(id);
                people::want(sl, vec![id.to_string()]).await;
            }
        }
        "emoji_changed" => {
            let sl = sl.clone();
            tokio::spawn(async move {
                if let Err(e) = sync::emoji(&sl).await {
                    warn!("the workspace's emoji: {e:#}");
                }
            });
        }
        "channel_joined" | "group_joined" | "mpim_joined" | "im_created" => {
            if let Some(id) = event.get("channel").and_then(|c| sync::describe(sl, c)) {
                sync::apply_prefs(sl);
                sl.chat_changed(&id).await;
            }
        }
        "im_open" | "mpim_open" => {
            let chat = text_of(event, "channel");
            let user = text_of(event, "user");
            let described = if kind == "im_open" {
                json!({"id": chat, "is_im": true, "user": user})
            } else {
                json!({"id": chat, "is_mpim": true})
            };
            if sl.store.chat(chat).ok().flatten().is_none()
                && sync::describe(sl, &described).is_some()
            {
                sl.chat_changed(chat).await;
            }
        }
        "channel_left" | "group_left" | "channel_archive" | "group_archive" | "channel_deleted"
        | "group_deleted" | "im_close" | "mpim_close" => {
            let chat = match event.get("channel") {
                Some(Value::Object(c)) => c.get("id").and_then(Value::as_str).unwrap_or_default(),
                _ => text_of(event, "channel"),
            };
            if !chat.is_empty() && sl.store.delete_chat(chat).is_ok() {
                sl.notes.forget(chat).await;
                sl.chat_changed(chat).await;
                if let Some(bus) = sl.bus.get() {
                    bus.history("").await;
                }
            }
        }
        "channel_rename" | "group_rename" => {
            let channel = &event["channel"];
            let (chat, name) = (text_of(channel, "id"), text_of(channel, "name"));
            if !chat.is_empty()
                && sl
                    .store
                    .describe_chat(chat, true, Some(name), None, None, None)
                    .is_ok()
            {
                sl.chat_changed(chat).await;
            }
        }
        "pref_change" => {
            let name = text_of(event, "name");
            if matches!(name, "all_notifications_prefs" | "muted_channels") {
                let value = event
                    .get("value")
                    .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string))
                    .unwrap_or_default();
                sl.set_prefs(name, &value);
                sync::apply_prefs(sl);
                if let Some(bus) = sl.bus.get() {
                    bus.history("").await;
                }
            }
        }
        "subteam_self_added" => {
            sl.my_groups
                .lock()
                .unwrap()
                .insert(text_of(event, "subteam_id").to_string());
        }
        "subteam_self_removed" => {
            sl.my_groups
                .lock()
                .unwrap()
                .remove(text_of(event, "subteam_id"));
        }
        kind if PASSED.contains(&kind) => {}
        kind => {
            if sl.unknown_events.lock().unwrap().insert(kind.to_string()) {
                debug!(
                    "an event not read here: {kind}: {}",
                    super::shortened(event)
                );
            }
        }
    }
}

/// A message saved for later elsewhere, the old way (`star_added`, `star_removed`).
async fn on_star(sl: &Arc<Sl>, event: &Value, starred: bool) {
    let item = &event["item"];
    let (chat, ts) = (
        text_of(item, "channel"),
        item.pointer("/message/ts")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    );
    if !chat.is_empty()
        && !ts.is_empty()
        && sl.store.set_starred(chat, ts, starred).unwrap_or(false)
    {
        sl.announce(chat, ts).await;
    }
}

async fn on_message_event(sl: &Arc<Sl>, event: &Value) {
    let chat = text_of(event, "channel");
    if chat.is_empty() {
        return;
    }
    match text_of(event, "subtype") {
        "message_changed" => changed(sl, chat, &event["message"]).await,
        "message_deleted" => deleted(sl, chat, text_of(event, "deleted_ts")).await,
        "message_replied" => {
            let parent = &event["message"];
            if let Ok(Some((incoming, _))) = sync::keep(sl, chat, parent, false) {
                sl.announce(chat, &incoming.id).await;
            }
        }
        _ => incoming(sl, chat, event).await,
    }
}

/// A message changed: edited, its replies' count, its unfurls, deleted with replies left.
async fn changed(sl: &Arc<Sl>, chat: &str, message: &Value) {
    let ts = text_of(message, "ts");
    let was = sl.store.message(chat, ts).ok().flatten();
    if text_of(message, "subtype") == "tombstone" {
        if sl.store.revoke_message(chat, ts).unwrap_or(false) {
            let _ = sync::keep(sl, chat, message, false);
            sl.announce(chat, ts).await;
            sl.chat_changed(chat).await;
        }
        return;
    }
    let Ok(Some((incoming, added))) = sync::keep(sl, chat, message, false) else {
        return;
    };
    if !added
        && message.get("edited").is_some()
        && was.as_ref().is_some_and(|was| was.text != incoming.text)
        && let Err(e) = sl.store.edit_message(chat, ts, &incoming.text)
    {
        warn!("an edit in {chat}: {e}");
    }
    sl.announce(chat, ts).await;
    if !incoming.parent.is_empty() {
        sl.announce(chat, &incoming.parent).await;
    }
    sl.chat_changed(chat).await;
}

async fn deleted(sl: &Arc<Sl>, chat: &str, ts: &str) {
    if ts.is_empty() {
        return;
    }
    let has_replies = sl.store.replies_of(chat, ts).is_some_and(|r| r.count > 0);
    let gone = if has_replies {
        sl.store.revoke_message(chat, ts)
    } else {
        sl.store.delete_message(chat, ts)
    };
    if gone.unwrap_or(false)
        && let Some(bus) = sl.bus.get()
    {
        if has_replies {
            sl.announce(chat, ts).await;
        } else {
            bus.deleted(chat, ts).await;
        }
        bus.chat_changed(chat).await;
    }
}

/// What a chat's notifications are titled: a DM with the person, a channel "#name", a group
/// DM with its people.
fn title(sl: &Sl, chat: &str, kind: &str) -> String {
    let name = sl.chat_title(chat);
    if matches!(kind, "channel" | "private") {
        format!("#{name}")
    } else {
        name
    }
}

/// A chat a message came to that isn't known here (a DM someone just opened): what Slack
/// says of it.
async fn ensure_known(sl: &Arc<Sl>, chat: &str) {
    if !sl.store.kind(chat).is_empty() || chat.starts_with('~') {
        return;
    }
    let Ok(api) = sl.api() else { return };
    match api.call("conversations.info", &[("channel", chat)]).await {
        Ok(answer) => {
            if let Some(conversation) = answer.get("channel")
                && sync::describe(sl, conversation).is_some()
            {
                sync::apply_prefs(sl);
                if let Some(person) = sl.dm_people.lock().unwrap().get(chat).cloned() {
                    let sl = sl.clone();
                    tokio::spawn(async move { people::want(&sl, vec![person]).await });
                }
            }
        }
        Err(e) => warn!("what {chat} is: {e:#}"),
    }
}

/// A new message from the socket.
async fn incoming(sl: &Arc<Sl>, chat: &str, message: &Value) {
    ensure_known(sl, chat).await;
    let kept = match sync::keep(sl, chat, message, true) {
        Ok(Some((incoming, true))) => incoming,
        Ok(_) => return,
        Err(e) => {
            warn!("keeping a message of {chat}: {e:#}");
            return;
        }
    };
    super::emoji_wanted(sl, message);
    if kept.sender.starts_with(['U', 'W']) {
        let (sl, sender) = (sl.clone(), kept.sender.clone());
        tokio::spawn(async move { people::want(&sl, vec![sender]).await });
    }
    sl.announce(chat, &kept.id).await;
    let parent = kept.parent.clone();
    if !parent.is_empty() {
        sl.announce(chat, &parent).await;
    }
    if kept.from_me {
        sl.notes.forget(&notes::key(chat, &parent)).await;
        if !parent.is_empty() {
            sync::threads_changed(sl).await;
        }
        sl.chat_changed(chat).await;
        return;
    }
    if kept.kind == "notice" {
        sl.chat_changed(chat).await;
        return;
    }
    let kind = sl.store.kind(chat);
    let read = text::read_message(message, &sl.names());
    let (judged, names_me) = {
        let prefs = sl.prefs.lock().unwrap().clone();
        let groups = sl.my_groups.lock().unwrap().clone();
        let me = sl.me_id();
        let names_me = read
            .mention_ids
            .iter()
            .any(|id| *id == me || groups.contains(id));
        (
            notes::judge(
                &prefs,
                chat,
                &kind,
                &Naming {
                    ids: &read.mention_ids,
                    text: &read.text,
                },
                &me,
                &groups,
            ),
            names_me,
        )
    };
    let fresh = super::now() - kept.ts < 120;
    if judged.for_you {
        add_activity(sl, chat, &kept, "mention", "").await;
    }
    if parent.is_empty() || kept.in_chat {
        if judged.for_you {
            let _ = sl.store.set_mentioned(chat);
        }
        sl.chat_changed(chat).await;
        if judged.notifies && fresh && !sl.on_screen(chat) {
            notify(sl, chat, "", &kind, &kept).await;
        }
    }
    if parent.is_empty() {
        return;
    }
    let was_followed = sl
        .store
        .replies_of(chat, &parent)
        .is_some_and(|r| r.following);
    let theirs_to_mine = sl
        .store
        .message(chat, &parent)
        .ok()
        .flatten()
        .is_some_and(|p| p.me);
    let followed = was_followed || (judged.for_you && names_me);
    if followed && !was_followed {
        follow_for_mention(sl, chat, &parent);
    }
    if judged.for_you {
        let _ = sl.store.set_replies_mentioned(chat, &parent);
    } else if theirs_to_mine {
        add_activity(sl, chat, &kept, "reply", "").await;
    }
    if followed {
        let line = format!(
            "{}: {}",
            sl.chat_title(chat),
            crate::store::preview(&kept.text)
        );
        let _ = sl.store.set_last(sync::THREADS, kept.ts, &line);
        sync::threads_changed(sl).await;
        sl.chat_changed(chat).await;
    }
    let muted = sl.prefs.lock().unwrap().muted(chat);
    let wanted = (was_followed && !muted) || (judged.for_you && judged.notifies);
    if wanted && fresh && !kept.in_chat && !sl.on_screen_replies(chat, &parent) {
        notify(sl, chat, &parent, &kind, &kept).await;
    }
}

/// A reply naming you in replies you didn't follow: Slack follows them for you, so they
/// count from this one on.
fn follow_for_mention(sl: &Sl, chat: &str, parent: &str) {
    let replies = sl.store.replies_of(chat, parent).unwrap_or_default();
    let done = sl.store.set_following(chat, parent, true).and_then(|()| {
        sl.store
            .set_replies_read(chat, parent, &replies.read_ts, replies.unread + 1)
    });
    if let Err(e) = done {
        warn!("following replies in {chat}: {e}");
    }
}

async fn notify(sl: &Sl, chat: &str, parent: &str, kind: &str, kept: &Incoming) {
    let name = if kept.sender_name.is_empty() || kept.sender.starts_with(['U', 'W']) {
        sl.person_name(&kept.sender)
    } else {
        kept.sender_name.clone()
    };
    let text = crate::store::preview(&kept.text);
    let line = if kind == "dm" && parent.is_empty() {
        text
    } else {
        format!(
            "{}: {text}",
            name.split_whitespace().next().unwrap_or(&name)
        )
    };
    let mut title = title(sl, chat, kind);
    if !parent.is_empty() {
        title = format!("{title} · replies");
    }
    let picture = if kind == "dm" {
        let file = people::picture(sl, &kept.sender);
        (!file.is_empty()).then(|| file.into())
    } else {
        None
    };
    notes::show(sl, chat, parent, &title, line, picture).await;
}

/// A line on the Activity row: a mention of you, a reply to yours, a reaction to yours.
/// Its id is the message's (a reaction's: the message's, then "~who~emoji").
async fn add_activity(sl: &Sl, chat: &str, kept: &Incoming, what: &str, emoji: &str) {
    let Ok(mut raw) = serde_json::from_slice::<Value>(&kept.raw) else {
        return;
    };
    raw["_origin"] = json!(chat);
    raw["_activity"] = json!(what);
    raw["_message"] = json!(kept.id);
    if !emoji.is_empty() {
        raw["_emoji"] = json!(emoji);
    }
    let id = if what == "reaction" {
        format!("{}~{}~{emoji}", kept.id, kept.sender)
    } else {
        kept.id.clone()
    };
    let raw = serde_json::to_vec(&raw).unwrap_or_default();
    let line = Message {
        chat: ACTIVITY,
        id: &id,
        sender: &kept.sender,
        sender_name: &kept.sender_name,
        from_me: false,
        ts: kept.ts,
        kind: kept.kind,
        text: &kept.text,
        quoted: "",
        quoted_id: "",
        status: status::SENT,
        raw: Some(&raw),
    };
    if sl.store.add_message(&line, true, true).unwrap_or(false) {
        sl.announce(ACTIVITY, &id).await;
        sl.chat_changed(ACTIVITY).await;
    }
}

async fn on_reaction(sl: &Arc<Sl>, event: &Value, added: bool) {
    let item = &event["item"];
    if text_of(item, "type") != "message" {
        return;
    }
    let (chat, ts, name, user) = (
        text_of(item, "channel"),
        text_of(item, "ts"),
        text_of(event, "reaction"),
        text_of(event, "user"),
    );
    if chat.is_empty() || ts.is_empty() || name.is_empty() {
        return;
    }
    reactions::changed(sl, chat, ts, name, user, added).await;
    let me = sl.me_id();
    if added && text_of(event, "item_user") == me && user != me {
        let Ok(Some((Some(raw), _))) = sl.store.raw(chat, ts) else {
            return;
        };
        let Ok(message) = serde_json::from_slice::<Value>(&raw) else {
            return;
        };
        let Some(mut kept) = sync::read(&message, &me, &sl.names()) else {
            return;
        };
        kept.sender = user.to_string();
        kept.sender_name = sl.person_name(user);
        kept.ts = event
            .get("event_ts")
            .and_then(Value::as_str)
            .map_or_else(super::now, sync::seconds);
        add_activity(sl, chat, &kept, "reaction", name).await;
    }
}

/// Read up to a point elsewhere (another device, the browser).
async fn on_marked(sl: &Arc<Sl>, event: &Value) {
    let (chat, ts) = (text_of(event, "channel"), text_of(event, "ts"));
    if chat.is_empty() {
        return;
    }
    sl.marks
        .lock()
        .unwrap()
        .entry(chat.to_string())
        .or_default()
        .0 = ts.to_string();
    let newest = sl.store.newest(chat).map(|(id, _)| id).unwrap_or_default();
    let left = event.get("unread_count_display").and_then(Value::as_u64);
    let mentions = event
        .get("num_mentions_display")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    // (Slack's own count decides; without one, whether we hold anything newer)
    let all_read = match left {
        Some(left) => left == 0,
        None => !sync::later(&newest, ts),
    };
    let done = if all_read {
        sl.notes.forget(chat).await;
        sl.store.set_read(chat)
    } else {
        let kind = sl.store.kind(chat);
        sl.store
            .set_read(chat)
            .and_then(|()| {
                sl.store.describe_chat(
                    chat,
                    kind != "dm",
                    None,
                    Some(left.unwrap_or(1).max(1) as u32),
                    None,
                    None,
                )
            })
            .and_then(|()| {
                if mentions > 0 {
                    sl.store.set_mentioned(chat)
                } else {
                    Ok(())
                }
            })
    };
    if let Err(e) = done {
        warn!("{chat} read elsewhere: {e}");
    }
    sl.chat_changed(chat).await;
}

/// Someone typing: shown only in the chat on screen, or among the replies on screen.
async fn on_typing(sl: &Arc<Sl>, event: &Value) {
    let (chat, who, parent) = (
        text_of(event, "channel"),
        text_of(event, "user"),
        text_of(event, "thread_ts"),
    );
    if chat.is_empty() || who.is_empty() || who == sl.me_id() {
        return;
    }
    let on_screen = if parent.is_empty() {
        sl.on_screen(chat)
    } else {
        sl.on_screen_replies(chat, parent)
    };
    if !on_screen {
        return;
    }
    let Some(bus) = sl.bus.get() else { return };
    // (the shell shows it in the chat and in its replies on screen alike)
    bus.activity(chat, who, "typing").await;
    let key = (chat.to_string(), parent.to_string(), who.to_string());
    let turn = {
        let mut turns = sl.typing_turns.lock().unwrap();
        let turn = turns.entry(key.clone()).or_default();
        *turn += 1;
        *turn
    };
    let sl = sl.clone();
    tokio::spawn(async move {
        tokio::time::sleep(TYPING_FOR).await;
        let latest = sl.typing_turns.lock().unwrap().get(&key).copied() == Some(turn);
        if latest && let Some(bus) = sl.bus.get() {
            let (chat, _, who) = &key;
            bus.activity(chat, who, "").await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Shown, Store};

    fn slack() -> Arc<Sl> {
        let sl = Sl::for_tests(Store::in_memory().unwrap());
        sync::listed_elsewhere(&sl).unwrap();
        sl.store.set_meta("me", "U_ME").unwrap();
        for (chat, kind) in [("C1", "channel"), ("D1", "dm")] {
            sync::describe(&sl, &json!({"id": chat, "name": "general", "is_member": true, "is_im": kind == "dm", "user": "U1", "created": 10})).unwrap();
        }
        sl
    }

    fn message(chat: &str, user: &str, ts: &str, text: &str) -> Value {
        json!({"type": "message", "channel": chat, "user": user, "text": text, "ts": ts})
    }

    #[tokio::test]
    async fn new_messages_count_as_slack_counts_them() {
        let sl = slack();
        sl.store.quiet_groups();
        // a channel's ordinary message: unread, not counted
        on_event(&sl, &message("C1", "U1", "100.000001", "hello all")).await;
        let chat = sl.store.chat("C1").unwrap().unwrap();
        assert_eq!(
            (chat.unread, chat.mentioned, chat.last.as_str()),
            (1, false, "hello all")
        );
        assert_eq!(sl.store.unread(), 0);
        // one naming you: counted, and on the Activity row
        on_event(&sl, &message("C1", "U1", "101.000001", "<@U_ME> look")).await;
        assert!(sl.store.chat("C1").unwrap().unwrap().mentioned);
        assert_eq!(sl.store.unread(), 1);
        let activity = sl.store.messages(ACTIVITY, 0, 10).unwrap();
        assert_eq!(
            activity.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["101.000001"]
        );
        // a DM always counts
        on_event(&sl, &message("D1", "U1", "102.000001", "hi")).await;
        assert_eq!(sl.store.unread(), 2);
        // read elsewhere
        on_event(&sl, &json!({"type": "channel_marked", "channel": "C1", "ts": "101.000001", "unread_count_display": 0})).await;
        on_event(
            &sl,
            &json!({"type": "im_marked", "channel": "D1", "ts": "102.000001"}),
        )
        .await;
        assert_eq!(sl.store.unread(), 0);
        // the same message again changes nothing
        on_event(&sl, &message("D1", "U1", "102.000001", "hi")).await;
        assert_eq!(sl.store.unread(), 0);
    }

    #[tokio::test]
    async fn edits_deletions_and_reactions() {
        let sl = slack();
        on_event(&sl, &message("C1", "U1", "100.000001", "helo")).await;
        on_event(&sl, &json!({"type": "message", "subtype": "message_changed", "channel": "C1", "hidden": true,
            "message": {"type": "message", "user": "U1", "text": "hello", "ts": "100.000001", "edited": {"user": "U1", "ts": "105.0"}},
            "previous_message": {"text": "helo"}})).await;
        let shown = sl.store.message("C1", "100.000001").unwrap().unwrap();
        assert_eq!((shown.text.as_str(), shown.edited), ("hello", true));
        // a change that isn't an edit (an unfurl) leaves it unedited
        on_event(&sl, &message("C1", "U1", "101.000001", "see https://x.io")).await;
        on_event(&sl, &json!({"type": "message", "subtype": "message_changed", "channel": "C1",
            "message": {"type": "message", "user": "U1", "text": "see https://x.io", "ts": "101.000001", "attachments": [{"title": "X"}]}})).await;
        assert!(
            !sl.store
                .message("C1", "101.000001")
                .unwrap()
                .unwrap()
                .edited
        );
        // reactions, several of one person's
        for (name, user) in [("+1", "U1"), ("+1", "U_ME"), ("heart", "U_ME")] {
            on_event(
                &sl,
                &json!({"type": "reaction_added", "user": user, "reaction": name, "item_user": "U1",
                "item": {"type": "message", "channel": "C1", "ts": "100.000001"}}),
            )
            .await;
        }
        let mut shown = sl.store.message("C1", "100.000001").unwrap().unwrap();
        sl.dress_in("C1", &mut shown);
        assert_eq!(
            (shown.reactions.as_str(), shown.reacted.as_str()),
            ("👍 2 ❤️", "👍")
        );
        assert_eq!(shown.yours, ["👍", "❤️"]);
        on_event(
            &sl,
            &json!({"type": "reaction_removed", "user": "U1", "reaction": "+1",
            "item": {"type": "message", "channel": "C1", "ts": "100.000001"}}),
        )
        .await;
        let mut shown = sl.store.message("C1", "100.000001").unwrap().unwrap();
        sl.dress_in("C1", &mut shown);
        assert_eq!(shown.reactions, "👍 ❤️");
        // a reaction to yours is on the Activity row
        on_event(&sl, &message("C1", "U_ME", "102.000001", "mine")).await;
        on_event(&sl, &json!({"type": "reaction_added", "user": "U1", "reaction": "tada", "item_user": "U_ME", "event_ts": "103.0",
            "item": {"type": "message", "channel": "C1", "ts": "102.000001"}})).await;
        let activity = sl.store.messages(ACTIVITY, 0, 10).unwrap();
        assert_eq!(activity.last().unwrap().id, "102.000001~U1~tada");
        let mut row = activity.last().unwrap().clone();
        sl.dress_in(ACTIVITY, &mut row);
        assert_eq!(
            (
                row.origin.as_str(),
                row.activity.as_str(),
                row.reactions.as_str(),
                row.text.as_str()
            ),
            ("C1", "reaction", "🎉", "mine")
        );
        // deleted: gone, unless it has replies (then it stays, saying so)
        on_event(&sl, &json!({"type": "message", "subtype": "message_deleted", "channel": "C1", "deleted_ts": "101.000001"})).await;
        assert!(sl.store.message("C1", "101.000001").unwrap().is_none());
        sl.store
            .set_replies("C1", "100.000001", 1, 110, &["U1".into()], None)
            .unwrap();
        on_event(&sl, &json!({"type": "message", "subtype": "message_deleted", "channel": "C1", "deleted_ts": "100.000001"})).await;
        assert_eq!(
            sl.store.message("C1", "100.000001").unwrap().unwrap().kind,
            "deleted"
        );
    }

    #[tokio::test]
    async fn replies_go_under_their_message_and_followed_ones_count_on_threads() {
        let sl = slack();
        sl.store.quiet_groups();
        on_event(&sl, &message("C1", "U_ME", "100.000001", "who's in?")).await;
        // Slack follows your message's replies for you, and says so
        on_event(
            &sl,
            &json!({"type": "thread_subscribed", "subscription": {"type": "thread", "channel": "C1",
            "thread_ts": "100.000001", "last_read": "100.000001", "active": true}}),
        )
        .await;
        on_event(&sl, &json!({"type": "message", "channel": "C1", "user": "U1", "text": "me", "ts": "101.000001", "thread_ts": "100.000001"})).await;
        on_event(&sl, &json!({"type": "message", "subtype": "message_replied", "channel": "C1", "hidden": true,
            "message": {"type": "message", "user": "U_ME", "text": "who's in?", "ts": "100.000001", "thread_ts": "100.000001",
                        "reply_count": 1, "reply_users": ["U1"], "latest_reply": "101.000001", "subscribed": true, "last_read": "100.000001"}})).await;
        // not in the chat, counted on Threads, and a reply to yours is Activity
        assert_eq!(sl.store.messages("C1", 0, 10).unwrap().len(), 1);
        assert_eq!(sl.store.chat("C1").unwrap().unwrap().unread, 0);
        let parent = sl.store.message("C1", "100.000001").unwrap().unwrap();
        assert_eq!(
            (parent.replies, parent.following, parent.unread_replies),
            (1, true, 1)
        );
        assert_eq!(sl.store.chat(sync::THREADS).unwrap().unwrap().unread, 1);
        assert_eq!(sl.store.unread(), 1);
        assert_eq!(
            sl.store.messages(ACTIVITY, 0, 10).unwrap()[0].id,
            "101.000001"
        );
        let threads = replies::threads_list(&sl, 0, 10);
        assert_eq!(
            threads
                .iter()
                .map(|m| (m.id.as_str(), m.origin.as_str(), m.origin_name.as_str()))
                .collect::<Vec<_>>(),
            [("100.000001", "C1", "general")]
        );
        // one sent to the chat too shows there
        on_event(&sl, &json!({"type": "message", "subtype": "thread_broadcast", "channel": "C1", "user": "U1", "text": "also",
            "ts": "102.000001", "thread_ts": "100.000001"})).await;
        assert_eq!(sl.store.messages("C1", 0, 10).unwrap().len(), 2);
        // read in the browser
        on_event(
            &sl,
            &json!({"type": "thread_marked", "subscription": {"type": "thread", "channel": "C1",
            "thread_ts": "100.000001", "last_read": "102.000001", "unread_count": 0}}),
        )
        .await;
        assert_eq!(sl.store.chat(sync::THREADS).unwrap().unwrap().unread, 0);
        on_event(&sl, &json!({"type": "thread_unsubscribed", "subscription": {"channel": "C1", "thread_ts": "100.000001"}})).await;
        assert!(replies::threads_list(&sl, 0, 10).is_empty());
    }

    #[tokio::test]
    async fn a_chat_carries_its_newest_unread_followed_reply() {
        use crate::bus::Backend;
        let sl = slack();
        people::learn(
            &sl,
            "U1",
            people::Person {
                name: "Alice Smith".into(),
                ..Default::default()
            },
        )
        .await;
        on_event(&sl, &message("C1", "U2", "100.000001", "plans?")).await;
        on_event(&sl, &message("C1", "U2", "200.000001", "lunch?")).await;
        // a reply naming you in replies you didn't follow: followed, counted
        on_event(&sl, &json!({"type": "message", "channel": "C1", "user": "U1", "text": "<@U_ME> thoughts?", "ts": "110.000001", "thread_ts": "100.000001"})).await;
        let mut row = sl.store.chat("C1").unwrap().unwrap();
        sl.dress_chat(&mut row);
        assert_eq!(
            (
                row.replies_unread,
                row.replies_ts,
                row.replies_parent.as_str()
            ),
            (1, 110, "100.000001")
        );
        assert_eq!(row.replies_line, "Alice: @U_ME thoughts?");
        assert_eq!(row.unread, 2, "the chat's own count is apart");
        // a reply among replies nobody follows changes nothing
        on_event(&sl, &json!({"type": "message", "channel": "C1", "user": "U1", "text": "pizza", "ts": "210.000001", "thread_ts": "200.000001"})).await;
        let mut row = sl.store.chat("C1").unwrap().unwrap();
        sl.dress_chat(&mut row);
        assert_eq!(
            (row.replies_unread, row.replies_parent.as_str()),
            (1, "100.000001")
        );
        // read in the browser
        on_event(
            &sl,
            &json!({"type": "thread_marked", "subscription": {"type": "thread", "channel": "C1",
            "thread_ts": "100.000001", "last_read": "110.000001", "unread_count": 0}}),
        )
        .await;
        let mut row = sl.store.chat("C1").unwrap().unwrap();
        sl.dress_chat(&mut row);
        assert_eq!(
            (
                row.replies_unread,
                row.replies_ts,
                row.replies_line.as_str()
            ),
            (0, 0, "")
        );
    }

    #[tokio::test]
    async fn huddles_pins_and_saved_from_the_socket() {
        use crate::bus::Backend;
        let sl = slack();
        let room = |people: Value, ended: bool| json!({"id": "R1", "channels": ["C1"], "participants": people, "has_ended": ended});
        on_event(&sl, &json!({"type": "sh_room_join", "user": "U1", "huddle": {"channel_id": "C1"}, "room": room(json!(["U1"]), false)})).await;
        let mut row = sl.store.chat("C1").unwrap().unwrap();
        sl.dress_chat(&mut row);
        assert!(row.huddle);
        on_event(&sl, &json!({"type": "sh_room_leave", "user": "U1", "huddle": {"channel_id": "C1"}, "room": room(json!([]), true)})).await;
        let mut row = sl.store.chat("C1").unwrap().unwrap();
        sl.dress_chat(&mut row);
        assert!(!row.huddle);
        assert!(!sl.unknown_events.lock().unwrap().contains("sh_room_join"));
        on_event(&sl, &message("C1", "U1", "100.000001", "the plan")).await;
        on_event(&sl, &json!({"type": "pin_added", "channel_id": "C1", "event_ts": "101.0", "item": {"type": "message", "channel": "C1", "message": {"ts": "100.000001"}}})).await;
        assert_eq!(
            sl.store.pins("C1").unwrap(),
            [("100.000001".to_string(), "the plan".to_string())]
        );
        on_event(&sl, &json!({"type": "star_added", "item": {"type": "message", "channel": "C1", "message": {"ts": "100.000001"}}})).await;
        assert!(
            sl.store
                .message("C1", "100.000001")
                .unwrap()
                .unwrap()
                .starred
        );
    }

    #[tokio::test]
    async fn chats_come_go_and_are_renamed() {
        let sl = slack();
        on_event(&sl, &json!({"type": "channel_joined", "channel": {"id": "C2", "name": "design", "is_channel": true, "is_member": true, "created": 5, "num_members": 7}})).await;
        let chat = sl.store.chat("C2").unwrap().unwrap();
        assert_eq!(
            (chat.name.as_str(), chat.kind.as_str(), chat.members),
            ("design", "channel", 7)
        );
        on_event(
            &sl,
            &json!({"type": "channel_rename", "channel": {"id": "C2", "name": "design-team"}}),
        )
        .await;
        assert_eq!(sl.store.chat("C2").unwrap().unwrap().name, "design-team");
        on_event(&sl, &json!({"type": "channel_left", "channel": "C2"})).await;
        assert!(sl.store.chat("C2").unwrap().is_none());
        // a group DM counts every message, as a channel set to every message does
        on_event(&sl, &json!({"type": "mpim_joined", "channel": {"id": "G1", "is_mpim": true, "name": "mpdm-a--b-1", "created": 5}})).await;
        assert!(sl.store.chat("G1").unwrap().unwrap().loud);
        assert!(!sl.store.chat("C1").unwrap().unwrap().loud);
        on_event(
            &sl,
            &json!({"type": "im_open", "channel": "D2", "user": "U2"}),
        )
        .await;
        let dm = sl.store.chat("D2").unwrap().unwrap();
        assert_eq!(
            (dm.kind.as_str(), dm.person.as_str(), dm.group),
            ("dm", "U2", false)
        );
        // a muted channel's mention counts nothing
        on_event(&sl, &json!({"type": "pref_change", "name": "all_notifications_prefs", "value": "{\"channels\":{\"C1\":{\"muted\":true}}}"})).await;
        assert!(sl.store.chat("C1").unwrap().unwrap().muted);
        sl.store.quiet_groups();
        on_event(&sl, &message("C1", "U1", "200.000001", "<@U_ME> hi")).await;
        assert_eq!(sl.store.unread(), 0);
        on_event(&sl, &json!({"type": "something_new", "x": 1})).await;
        assert!(sl.unknown_events.lock().unwrap().contains("something_new"));
    }

    #[tokio::test]
    async fn typing_goes_at_most_every_3_s_and_among_the_replies_on_screen() {
        use crate::bus::Backend;
        let sl = slack();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        *sl.outbox.lock().unwrap() = Some(tx);
        let mut sent = || -> Vec<Value> {
            std::iter::from_fn(|| rx.try_recv().ok())
                .map(|f| serde_json::from_str(&f).unwrap())
                .collect()
        };
        for (chat, what) in [
            ("C1", "typing"),
            ("C1", "typing"),
            ("C1", ""),
            ("C1", "recording"),
            (ACTIVITY, "typing"),
        ] {
            sl.typing(chat, what).await.unwrap();
        }
        let frames = sent();
        assert_eq!(frames.len(), 1);
        assert_eq!(
            (
                frames[0]["type"].as_str(),
                frames[0]["channel"].as_str(),
                frames[0].get("thread_ts")
            ),
            (Some("typing"), Some("C1"), None)
        );
        sl.viewing_replies("D1", "100.000001");
        sl.typing("D1", "typing").await.unwrap();
        assert_eq!(sent()[0]["thread_ts"], "100.000001");
    }

    #[tokio::test]
    async fn presence_and_pauses_from_the_socket() {
        let sl = slack();
        let _frames = {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            *sl.outbox.lock().unwrap() = Some(tx);
            rx
        };
        availability::watch(&sl, &["U1".to_string()]);
        on_event(
            &sl,
            &json!({"type": "presence_change", "presence": "away", "users": ["U1"]}),
        )
        .await;
        on_event(&sl, &json!({"type": "dnd_updated_user", "user": "U1", "event_ts": "1.0",
            "dnd_status": {"dnd_enabled": true, "next_dnd_start_ts": 1, "next_dnd_end_ts": super::super::now() + 600}})).await;
        on_event(
            &sl,
            &json!({"type": "user_change", "user": {"id": "U1", "name": "alice",
            "profile": {"display_name": "Alice", "image_72": "https://a/72.jpg"}}}),
        )
        .await;
        on_event(
            &sl,
            &json!({"type": "user_huddle_changed", "user": {"id": "U1",
            "profile": {"huddle_state": "in_a_huddle", "huddle_state_expiration_ts": 0}}}),
        )
        .await;
        let mut row = sl.store.chat("D1").unwrap().unwrap();
        crate::bus::Backend::dress_chat(&*sl, &mut row);
        assert_eq!(
            (
                row.presence.as_str(),
                row.paused,
                row.huddling,
                row.name.as_str()
            ),
            ("away", true, true, "Alice")
        );
        assert_eq!(
            sl.people.get("U1").unwrap().image,
            "https://a/72.jpg",
            "a partial user keeps the picture"
        );
        assert!(
            !sl.unknown_events
                .lock()
                .unwrap()
                .contains("presence_change")
        );
    }

    #[tokio::test]
    async fn a_senders_status_emoji_goes_beside_their_name() {
        let sl = slack();
        let url = "https://emoji.slack-edge.com/T1/parrot/1.gif";
        sl.custom.lock().unwrap().insert(
            "parrot".into(),
            super::super::emoji::Custom::Picture(url.into()),
        );
        let picture = super::super::emoji::file(&sl.emoji_dir, "parrot", url);
        std::fs::create_dir_all(&sl.emoji_dir).unwrap();
        std::fs::write(&picture, b"gif").unwrap();
        let statuses = [
            ("U1", ":palm_tree:", 0),
            ("U2", ":parrot:", 0),
            ("U3", ":palm_tree:", 1),
        ];
        for (id, emoji, until) in statuses {
            let person = people::Person {
                name: id.into(),
                status_emoji: emoji.into(),
                status_until: until,
                ..Default::default()
            };
            people::learn(&sl, id, person).await;
        }
        for (ts, user) in [
            ("100.000001", "U1"),
            ("101.000001", "U2"),
            ("102.000001", "U3"),
            ("103.000001", "U4"),
        ] {
            on_event(&sl, &message("C1", user, ts, "hi")).await;
        }
        let shown: Vec<Shown> = sl
            .store
            .messages("C1", 0, 10)
            .unwrap()
            .into_iter()
            .map(|mut m| {
                sl.dress_in("C1", &mut m);
                m
            })
            .collect();
        assert_eq!(
            shown
                .iter()
                .map(|m| m.sender_emoji.as_str())
                .collect::<Vec<_>>(),
            ["🌴", ":parrot:", "", ""]
        );
        assert_eq!(
            shown[1].emoji,
            [(
                ":parrot:".to_string(),
                picture.to_string_lossy().into_owned()
            )]
        );
        assert!(shown[0].emoji.is_empty());
        let _ = std::fs::remove_file(&picture);
    }
}
