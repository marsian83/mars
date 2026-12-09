use super::browse::joinable;
use super::groups::groups_of;
use super::manage::{NAME_CHARS, channel_name};
use crate::store::Chat;
use serde_json::json;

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
