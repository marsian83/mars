use super::browse::joinable;
use super::groups::groups_of;
use super::info::info;
use super::manage::{NAME_CHARS, channel_name};
use crate::lock::lock;
use crate::slack::Sl;
use crate::slack::events::on_event;
use crate::store::{Chat, ChatFacts, Store};
use serde_json::json;
use std::time::Instant;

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

#[tokio::test]
async fn channels_are_listed_afresh_for_browsing_once_you_left_one() {
    let sl = Sl::for_tests(Store::in_memory().unwrap());
    lock(&sl.browsed).at = Some(Instant::now());
    on_event(&sl, &json!({"type": "channel_left", "channel": "C1"})).await;
    assert!(lock(&sl.browsed).at.is_none());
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

#[tokio::test]
async fn a_chats_details_leave_out_disappearing_messages() {
    let store = Store::in_memory().unwrap();
    store
        .describe_chat("D1", false, ChatFacts::named(Some("Alice")))
        .unwrap();
    store.set_kind("D1", "dm", false).unwrap();
    let sl = Sl::for_tests(store);
    assert_eq!(info(&sl, "D1").await.unwrap().expiration, None);
}
