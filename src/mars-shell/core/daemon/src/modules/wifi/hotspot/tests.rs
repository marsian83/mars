use super::state::state_word;
use super::*;
use serde_json::Map;

const OWN_USER: &str = "alice";

fn read(state: &Value) -> HotspotState {
    HotspotState::read_for(&state.to_string(), OWN_USER)
}

fn shown_with(state: &HotspotState, failed: Option<String>) -> Value {
    topic(&Shown {
        state: &state.shown,
        asked: None,
        settings: None,
        stations: &[],
        bound: &Map::new(),
        summary: "Off".into(),
        failed,
    })
}

#[test]
fn a_run_that_failed_reads_as_off_and_its_reason_counts_only_from_a_start_before_it() {
    let state = read(&json!({"state": "failed", "detail": "No Wi-Fi adapter",
                                 "user": "alice", "since": 100.0}));
    assert!(!running(&state.shown, None));
    assert_eq!(
        state.failed_since(99.5),
        Some("No Wi-Fi adapter".to_string())
    );
    assert_eq!(state.failed_since(100.5), None, "left from an earlier run");
    let shown = shown_with(&state, state.failed_since(99.5));
    assert_eq!(
        (&shown["state"], &shown["running"], &shown["error"]),
        (&json!("off"), &json!(false), &json!("No Wi-Fi adapter"))
    );
    assert_eq!(shown_with(&state, None)["error"], Value::Null);
}

#[test]
fn a_run_that_is_still_going_shows_its_own_error_over_an_older_failure() {
    let state = read(&json!({"state": "error", "detail": "Can't share channel 6"}));
    let shown = shown_with(&state, Some("No Wi-Fi adapter".into()));
    assert_eq!(shown["error"], json!("Can't share channel 6"));
}

#[test]
fn a_run_that_is_on_or_stopped_has_no_reason_to_give() {
    for state in [
        json!({"state": "on", "since": 100.0}),
        json!({"state": "error", "detail": "Can't share channel 6", "since": 100.0}),
        json!({"state": "failed", "detail": "", "since": 100.0}),
        json!({"state": "failed", "detail": "No Wi-Fi adapter"}),
    ] {
        assert_eq!(read(&state).failed_since(0.0), None, "{state}");
    }
}

#[test]
fn another_users_run_reads_as_off_and_names_who_has_the_card() {
    let theirs = read(&json!({"state": "on", "user": "bob", "freq": 2437, "since": 100.0}));
    assert_eq!(theirs.shown, HotspotState::off().shown);
    assert_eq!(
        theirs.in_use_by(),
        Some("In use by bob's hotspot".to_string())
    );
    let their_failure = read(&json!({"state": "failed", "detail": "No Wi-Fi adapter",
                                         "user": "bob", "since": 100.0}));
    assert_eq!(their_failure, HotspotState::off());
    let ours = read(&json!({"state": "on", "user": "alice"}));
    assert_eq!((state_word(&ours.shown), ours.in_use_by()), ("on", None));
}

#[test]
fn what_is_not_a_state_reads_as_off() {
    for text in ["", "{", "[]", r#"{"detail": "x"}"#] {
        assert_eq!(
            HotspotState::read_for(text, OWN_USER),
            HotspotState::off(),
            "{text}"
        );
    }
}
