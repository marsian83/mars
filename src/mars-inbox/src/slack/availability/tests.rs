use crate::clock::unix_now;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::shown::emoji_shown;
use super::subscription::{MOST_SUBSCRIBED, subscription, wanted_people};
use super::*;
use crate::bus::{Availability, Me};
use crate::slack::people::{self, Person};
use crate::slack::{Sl, emoji, sync};
use crate::store::{Chat, Store};

fn slack() -> Arc<Sl> {
    let sl = Sl::for_tests(Store::in_memory().unwrap());
    sl.store.set_meta("me", "U_ME").unwrap();
    for (chat, person, ts) in [("D1", "U1", "100.000001"), ("D2", "U2", "200.000001")] {
        sync::describe(
            &sl,
            &json!({"id": chat, "is_im": true, "user": person, "created": 10}),
        )
        .unwrap();
        sl.store.set_last(chat, sync::seconds(ts), "hi").unwrap();
    }
    sl
}

fn frames(sl: &Sl) -> mpsc::UnboundedReceiver<String> {
    let (tx, rx) = mpsc::unbounded_channel();
    *sl.outbox.lock().unwrap() = Some(tx);
    rx
}

fn sent(rx: &mut mpsc::UnboundedReceiver<String>) -> Vec<Value> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|text| serde_json::from_str(&text).ok())
        .collect()
}

async fn watch_first_person_active(sl: &Arc<Sl>) {
    watch(sl, &["U1".to_string()]);
    on_presence(
        sl,
        &json!({"type": "presence_change", "presence": "active", "users": ["U1", "U2"]}),
    )
    .await;
}

#[test]
fn a_pause_is_a_snooze_or_the_schedule_now() {
    let snoozed = Dnd::of(
        &json!({"dnd_enabled": true, "next_dnd_start_ts": 5000, "next_dnd_end_ts": 6000,
                                  "snooze_enabled": true, "snooze_endtime": 1500, "snooze_remaining": 500}),
    );
    assert_eq!(
        snoozed,
        Dnd {
            enabled: true,
            from: 5000,
            to: 6000,
            snoozed_until: 1500
        }
    );
    assert_eq!(
        (
            snoozed.paused_until(1000),
            snoozed.paused_until(2000),
            snoozed.paused_until(5500)
        ),
        (1500, 0, 6000)
    );
    assert_eq!(
        (
            snoozed.next_change(1000),
            snoozed.next_change(2000),
            snoozed.next_change(5500),
            snoozed.next_change(7000)
        ),
        (Some(1500), Some(5000), Some(6000), None)
    );
    assert!(snoozed.scheduled_now(5500) && !snoozed.scheduled_now(1000));
    let off = Dnd::of(
        &json!({"dnd_enabled": false, "next_dnd_start_ts": "5000", "next_dnd_end_ts": "6000", "snooze_enabled": false, "snooze_endtime": 1500}),
    );
    assert_eq!((off.paused_until(5500), off.next_change(0)), (0, None));
}

#[test]
fn slack_hears_of_the_watched_and_you_only_while_anyone_is_watched() {
    assert!(subscription(&[], "U_ME").is_empty());
    let watched = [
        "U3".to_string(),
        "U9".to_string(),
        "U9".to_string(),
        "!here".to_string(),
    ];
    let named = |watched: &[String]| subscription(&wanted_people(watched), "U_ME");
    assert_eq!(named(&watched), ["U3", "U9", "U_ME"]);
    let many: Vec<String> = (0..MOST_SUBSCRIBED + 50).map(|n| format!("U{n}")).collect();
    assert_eq!(
        (named(&many).len(), named(&many).last().map(String::as_str)),
        (MOST_SUBSCRIBED, Some("U_ME"))
    );
    assert_eq!(wanted_people(&many).len(), MOST_SUBSCRIBED - 1);
}

#[tokio::test]
async fn presence_sub_follows_watch_and_each_connection() {
    let sl = slack();
    let mut rx = frames(&sl);
    connected(&sl);
    assert!(sent(&mut rx).is_empty(), "nobody until the shell watches");
    watch(&sl, &["U7".to_string()]);
    let frames = sent(&mut rx);
    assert_eq!(
        frames,
        [json!({"type": "presence_sub", "ids": ["U7", "U_ME"]})]
    );
    watch(&sl, &["U7".to_string()]);
    assert!(
        sent(&mut rx).is_empty(),
        "the same people again send nothing"
    );
    connected(&sl);
    assert_eq!(sent(&mut rx).len(), 1, "a new connection is told again");
    watch(&sl, &[]);
    assert_eq!(sent(&mut rx), [json!({"type": "presence_sub", "ids": []})]);
    connected(&sl);
    assert!(sent(&mut rx).is_empty());
}

#[tokio::test]
async fn a_watch_and_a_new_connection_at_once_leave_no_old_list() {
    let sl = slack();
    let mut rx = frames(&sl);
    let people: Vec<String> = (0..300).map(|n| format!("U{n}")).collect();
    for _ in 0..50 {
        let (a, b) = (Arc::clone(&sl), Arc::clone(&sl));
        let watching = people.clone();
        let one = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async {
                watch(&a, &watching);
                watch(&a, &[]);
            });
        });
        let two = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async { connected(&b) });
        });
        one.join().unwrap();
        two.join().unwrap();
        let last = sent(&mut rx).pop();
        assert!(
            last.is_none_or(|frame| frame["ids"] == json!([])),
            "the last word is nobody"
        );
    }
}

#[tokio::test]
async fn someone_watched_again_starts_afresh() {
    let sl = slack();
    let _rx = frames(&sl);
    watch(&sl, &["U1".to_string(), "U5".to_string()]);
    on_presence(
        &sl,
        &json!({"type": "presence_change", "presence": "active", "users": ["U1", "U5"]}),
    )
    .await;
    watch(&sl, &["U1".to_string()]);
    assert_eq!(
        of(&sl, "U5", unix_now()).presence,
        "",
        "someone no longer watched is forgotten"
    );
    assert!(!sl.availability.lock().unwrap().told.contains_key("U5"));
    on_presence(
        &sl,
        &json!({"type": "presence_change", "presence": "away", "user": "U5"}),
    )
    .await;
    assert_eq!(of(&sl, "U5", unix_now()).presence, "", "nor heard of");
    let at = unix_now();
    people::learn(
        &sl,
        "U5",
        Person {
            name: "Frank".into(),
            status_text: "Lunch".into(),
            status_until: at + 900,
            at,
            ..Person::default()
        },
    )
    .await;
    sl.availability.lock().unwrap().due.clear();
    watch(&sl, &["U1".to_string(), "U5".to_string()]);
    assert_eq!(
        sl.availability.lock().unwrap().due.get("U5"),
        Some(&(at + 900)),
        "a kept status's end is waited for"
    );
}

#[tokio::test]
async fn presence_reaches_only_the_watched_and_you() {
    let sl = slack();
    let _rx = frames(&sl);
    watch_first_person_active(&sl).await;
    on_presence(
        &sl,
        &json!({"type": "presence_change", "presence": "away", "user": "U_ME"}),
    )
    .await;
    assert_eq!(of(&sl, "U1", unix_now()).presence, "active");
    assert_eq!(
        of(&sl, "U2", unix_now()).presence,
        "",
        "nobody not subscribed to"
    );
    let told = sl.availability.lock().unwrap().told.clone();
    assert!(
        told.contains_key("U1") && told.contains_key("U_ME") && !told.contains_key("U2"),
        "only the watched and you"
    );
}

#[tokio::test]
async fn pauses_and_statuses_reach_the_shell_and_dm_rows() {
    let sl = slack();
    let _rx = frames(&sl);
    watch_first_person_active(&sl).await;
    let at = unix_now();
    on_dnd(&sl, &json!({"type": "dnd_updated_user", "user": "U1",
        "dnd_status": {"dnd_enabled": true, "next_dnd_start_ts": at - 60, "next_dnd_end_ts": at + 3600}})).await;
    let user = json!({"id": "U1", "name": "alice", "profile": {"display_name": "Alice", "status_emoji": ":palm_tree:",
        "status_text": "Away till Monday", "status_expiration": at + 600, "huddle_state": "in_a_huddle"}});
    let (id, person) = people::person_of(&user, at).unwrap();
    people::learn(&sl, &id, person).await;
    let shown = of(&sl, "U1", at);
    assert_eq!(
        shown,
        Availability {
            presence: "active".into(),
            paused: true,
            huddling: true,
            status_emoji: "🌴".into(),
            status_emoji_file: String::new(),
            status_text: "Away till Monday".into(),
            status_until: at + 600,
        }
    );
    assert_eq!(
        sl.availability.lock().unwrap().due.get("U1"),
        Some(&(at + 600))
    );
    let mut row = sl.store.chat("D1").unwrap().unwrap();
    crate::bus::Backend::dress_chat(&*sl, &mut row);
    assert_eq!(
        (
            row.presence.as_str(),
            row.paused,
            row.huddling,
            row.status_emoji.as_str()
        ),
        ("active", true, true, "🌴")
    );
    let mut channel = Chat::default();
    crate::bus::Backend::dress_chat(&*sl, &mut channel);
    assert_eq!(channel, Chat::default());
    assert_eq!(of(&sl, "U1", at + 601).status_text, "");
    watch(&sl, &[]);
    assert!(sl.availability.lock().unwrap().told.is_empty());
    assert_eq!(
        of(&sl, "U1", at).presence,
        "",
        "presence isn't kept while nobody watches"
    );
}

#[tokio::test]
async fn you_away_by_hand_paused_and_your_status() {
    let sl = slack();
    let at = unix_now();
    set_own_presence(&sl, "active");
    on_manual_presence(
        &sl,
        &json!({"type": "manual_presence_change", "presence": "away"}),
    )
    .await;
    on_dnd(&sl, &json!({"type": "dnd_updated", "dnd_status": {"dnd_enabled": false, "snooze_enabled": true, "snooze_endtime": at + 1800}})).await;
    people::learn(
        &sl,
        "U_ME",
        Person {
            name: "Me".into(),
            status_emoji: ":house_with_garden:".into(),
            status_text: "Working remotely".into(),
            ..Person::default()
        },
    )
    .await;
    let me_now = me(&sl, at);
    assert_eq!(
        me_now,
        Me {
            name: "Me".into(),
            picture: String::new(),
            presence: "away".into(),
            away_by_hand: true,
            paused_until: at + 1800,
            emoji: "🏡".into(),
            emoji_file: String::new(),
            text: "Working remotely".into(),
            until: 0,
        }
    );
    assert_eq!(
        sl.availability.lock().unwrap().told_me.as_ref(),
        Some(&me_now)
    );
    on_manual_presence(
        &sl,
        &json!({"type": "manual_presence_change", "presence": "active"}),
    )
    .await;
    assert_eq!(
        (me(&sl, at).away_by_hand, me(&sl, at).presence.as_str()),
        (false, "active")
    );
    watch(&sl, &["U1".to_string()]);
    watch(&sl, &[]);
    assert_eq!(
        me(&sl, at).presence,
        "active",
        "yours is kept while nobody is watched"
    );
}

#[test]
fn whether_you_set_yourself_away_is_unknown_until_slack_says() {
    let sl = slack();
    assert_eq!(sl.availability.lock().unwrap().away_by_hand(), None);
    assert!(!me(&sl, unix_now()).away_by_hand);
    set_away_by_hand(&sl, false);
    assert_eq!(sl.availability.lock().unwrap().away_by_hand(), Some(false));
}

#[test]
fn a_status_emoji_shows_as_its_character_or_the_workspaces_own() {
    let sl = Sl::for_tests(Store::in_memory().unwrap());
    sl.custom.lock().unwrap().insert(
        "partyparrot".into(),
        emoji::Custom::Picture("https://e/p.gif".into()),
    );
    sl.custom
        .lock()
        .unwrap()
        .insert("yay".into(), emoji::Custom::Standard("🎉"));
    assert_eq!(emoji_shown(&sl, ":smile:").0, "😄");
    assert_eq!(emoji_shown(&sl, ":yay:").0, "🎉");
    assert_eq!(emoji_shown(&sl, ":unknown-thing:").0, ":unknown-thing:");
    assert_eq!(emoji_shown(&sl, ""), (String::new(), String::new()));
}
