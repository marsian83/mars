use crate::clock::unix_now;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::slack::sync::{self, ACTIVITY};
use crate::slack::{self, Sl, availability, people, replies};
use crate::store::{Shown, Store, ThreadSummary};

use super::on_event;

fn workspace() -> Arc<Sl> {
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
    let sl = workspace();
    sl.store.quiet_groups();
    on_event(&sl, &message("C1", "U1", "100.000001", "hello all")).await;
    let chat = sl.store.chat("C1").unwrap().unwrap();
    assert_eq!(
        (chat.unread, chat.mentioned, chat.last.as_str()),
        (1, false, "hello all")
    );
    assert_eq!(sl.store.unread(), 0);
    on_event(&sl, &message("C1", "U1", "101.000001", "<@U_ME> look")).await;
    assert!(sl.store.chat("C1").unwrap().unwrap().mentioned);
    assert_eq!(sl.store.unread(), 1);
    let activity = sl.store.messages(ACTIVITY, 0, 10).unwrap();
    assert_eq!(
        activity.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["101.000001"]
    );
    on_event(&sl, &message("D1", "U1", "102.000001", "hi")).await;
    assert_eq!(sl.store.unread(), 2);
    on_event(&sl, &json!({"type": "channel_marked", "channel": "C1", "ts": "101.000001", "unread_count_display": 0})).await;
    on_event(
        &sl,
        &json!({"type": "im_marked", "channel": "D1", "ts": "102.000001"}),
    )
    .await;
    assert_eq!(sl.store.unread(), 0);
    on_event(&sl, &message("D1", "U1", "102.000001", "hi")).await;
    assert_eq!(sl.store.unread(), 0);
}

#[tokio::test]
async fn edits_show_but_unfurls_do_not() {
    let sl = &workspace();
    on_event(sl, &message("C1", "U1", "100.000001", "helo")).await;
    on_event(sl, &json!({"type": "message", "subtype": "message_changed", "channel": "C1", "hidden": true,
        "message": {"type": "message", "user": "U1", "text": "hello", "ts": "100.000001", "edited": {"user": "U1", "ts": "105.0"}},
        "previous_message": {"text": "helo"}})).await;
    let shown = sl.store.message("C1", "100.000001").unwrap().unwrap();
    assert_eq!((shown.text.as_str(), shown.edited), ("hello", true));
    on_event(sl, &message("C1", "U1", "101.000001", "see https://x.io")).await;
    on_event(sl, &json!({"type": "message", "subtype": "message_changed", "channel": "C1",
        "message": {"type": "message", "user": "U1", "text": "see https://x.io", "ts": "101.000001", "attachments": [{"title": "X"}]}})).await;
    assert!(
        !sl.store
            .message("C1", "101.000001")
            .unwrap()
            .unwrap()
            .edited
    );
}

#[tokio::test]
async fn reactions_count_each_person_once_per_emoji() {
    let sl = &workspace();
    on_event(sl, &message("C1", "U1", "100.000001", "hello")).await;
    for (name, user) in [("+1", "U1"), ("+1", "U_ME"), ("heart", "U_ME")] {
        on_event(
            sl,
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
        sl,
        &json!({"type": "reaction_removed", "user": "U1", "reaction": "+1",
        "item": {"type": "message", "channel": "C1", "ts": "100.000001"}}),
    )
    .await;
    let mut shown = sl.store.message("C1", "100.000001").unwrap().unwrap();
    sl.dress_in("C1", &mut shown);
    assert_eq!(shown.reactions, "👍 ❤️");
}

#[tokio::test]
async fn a_reaction_to_yours_is_on_the_activity_row() {
    let sl = &workspace();
    on_event(sl, &message("C1", "U_ME", "102.000001", "mine")).await;
    on_event(sl, &json!({"type": "reaction_added", "user": "U1", "reaction": "tada", "item_user": "U_ME", "event_ts": "103.0",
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
}

#[tokio::test]
async fn a_deleted_message_goes_unless_it_has_replies() {
    let sl = &workspace();
    on_event(sl, &message("C1", "U1", "100.000001", "hello")).await;
    on_event(sl, &message("C1", "U1", "101.000001", "see you")).await;
    on_event(sl, &json!({"type": "message", "subtype": "message_deleted", "channel": "C1", "deleted_ts": "101.000001"})).await;
    assert!(sl.store.message("C1", "101.000001").unwrap().is_none());
    sl.store
        .set_replies(
            "C1",
            "100.000001",
            ThreadSummary {
                count: 1,
                last_ts: 110,
                repliers: &["U1".into()],
                following: None,
            },
        )
        .unwrap();
    on_event(sl, &json!({"type": "message", "subtype": "message_deleted", "channel": "C1", "deleted_ts": "100.000001"})).await;
    assert_eq!(
        sl.store.message("C1", "100.000001").unwrap().unwrap().kind,
        "deleted"
    );
}

#[tokio::test]
async fn replies_go_under_their_message_and_followed_ones_count_on_threads() {
    let sl = workspace();
    sl.store.quiet_groups();
    on_event(&sl, &message("C1", "U_ME", "100.000001", "who's in?")).await;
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
    on_event(&sl, &json!({"type": "message", "subtype": "thread_broadcast", "channel": "C1", "user": "U1", "text": "also",
        "ts": "102.000001", "thread_ts": "100.000001"})).await;
    assert_eq!(sl.store.messages("C1", 0, 10).unwrap().len(), 2);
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
    let sl = workspace();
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
    on_event(&sl, &json!({"type": "message", "channel": "C1", "user": "U1", "text": "pizza", "ts": "210.000001", "thread_ts": "200.000001"})).await;
    let mut row = sl.store.chat("C1").unwrap().unwrap();
    sl.dress_chat(&mut row);
    assert_eq!(
        (row.replies_unread, row.replies_parent.as_str()),
        (1, "100.000001")
    );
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
    let sl = workspace();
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
    let sl = workspace();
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
    let sl = workspace();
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
    let sl = workspace();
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
        "dnd_status": {"dnd_enabled": true, "next_dnd_start_ts": 1, "next_dnd_end_ts": unix_now() + 600}})).await;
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
    let sl = workspace();
    let url = "https://emoji.slack-edge.com/T1/parrot/1.gif";
    sl.custom
        .lock()
        .unwrap()
        .insert("parrot".into(), slack::emoji::Custom::Picture(url.into()));
    let picture = slack::emoji::file(&sl.emoji_dir, "parrot", url);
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
    std::fs::remove_file(&picture).ok();
}
