use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::super::{Call, Msg, Outgoing, PAGE, PageKind, Thread, Words};
use super::*;

const NEWEST: i64 = 1000;

fn object(value: &Value) -> Msg {
    value.as_object().unwrap().clone()
}

fn row(id: i64) -> Msg {
    object(
        &json!({"id": id.to_string(), "sender": "bob", "ts": id, "kind": "text", "text": format!("message {id}")}),
    )
}

fn rows(from: i64, to: i64) -> Vec<Msg> {
    (from..=to).map(row).collect()
}

fn opened() -> Thread {
    let mut thread = Thread::new(object(&json!({"id": "trek", "group": true})), TimeZone::UTC);
    thread.open();
    thread.page(thread.serial, rows(NEWEST - 39, NEWEST), PageKind::Opening);
    thread.calls.clear();
    thread
}

fn jumped_to(id: i64, rows: Vec<Msg>) -> Thread {
    let mut thread = opened();
    assert!(thread.go_to(&id.to_string()));
    let kind = asked(&mut thread);
    thread.page(thread.serial, rows, kind);
    thread
}

fn asked(thread: &mut Thread) -> PageKind {
    thread
        .calls
        .drain(..)
        .find_map(|call| match call {
            Call::Around { kind, .. } => Some(kind),
            _ => None,
        })
        .unwrap()
}

fn shown(thread: &Thread) -> Vec<String> {
    thread
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Msg(id) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

fn ids(from: i64, to: i64) -> Vec<String> {
    (from..=to).map(|id| id.to_string()).collect()
}

fn words(said: &str) -> Words {
    Words {
        shown: said.into(),
        as_sent: said.into(),
        mentions: Vec::new(),
    }
}

#[test]
fn a_jump_shows_what_is_around_the_message_and_pages_both_ways() {
    let mut thread = jumped_to(100, rows(60, 140));
    assert_eq!(shown(&thread), ids(60, 140));
    assert!(thread.more && thread.away.newer);

    assert!(thread.newer() && !thread.newer());
    let kind = asked(&mut thread);
    thread.page(thread.serial, rows(140, 180), kind);
    assert!(thread.older());
    let kind = asked(&mut thread);
    thread.page(thread.serial, rows(20, 60), kind);
    assert_eq!(shown(&thread), ids(20, 180));
    assert!(thread.more && thread.away.newer);
}

#[test]
fn a_message_that_is_gone_leaves_the_chat_as_it_was() {
    for answer in [Vec::new(), rows(60, 99)] {
        let thread = jumped_to(100, answer);
        assert_eq!(shown(&thread), ids(NEWEST - 39, NEWEST));
        assert_eq!(thread.state()["not_found"], "100");
        assert_eq!(thread.state()["newer"], false);
    }
}

#[test]
fn a_failed_request_for_older_messages_can_be_made_again() {
    let mut thread = opened();
    assert!(thread.older() && !thread.older());
    thread.page_failed(thread.serial, PageKind::Older);
    assert_eq!(thread.state()["more"], true);
    assert_eq!(thread.state()["loading"], false);
    assert_eq!(thread.state()["older_failed"], true);
    assert_eq!(thread.replies_state()["older_failed"], true);
    assert!(thread.older());
    assert_eq!(thread.state()["older_failed"], false);
    thread.page(
        thread.serial,
        rows(NEWEST - 79, NEWEST - 40),
        PageKind::Older,
    );
    assert_eq!(shown(&thread), ids(NEWEST - 79, NEWEST));
}

#[test]
fn a_jump_that_failed_does_not_say_the_message_is_gone() {
    let mut thread = opened();
    thread.go_to("100");
    let kind = asked(&mut thread);
    thread.page_failed(thread.serial, kind);
    assert_eq!(shown(&thread), ids(NEWEST - 39, NEWEST));
    assert_eq!(thread.state()["not_found"], "");
    assert_eq!(thread.state()["not_reached"], "100");
    assert!(thread.go_to("100"));
    assert_eq!(thread.state()["not_reached"], "");
}

#[test]
fn only_the_last_of_two_jumps_lands() {
    let mut thread = opened();
    thread.go_to("100");
    let first = asked(&mut thread);
    thread.go_to("500");
    let second = asked(&mut thread);
    thread.page(thread.serial, rows(60, 140), first);
    assert_eq!(shown(&thread), ids(NEWEST - 39, NEWEST));
    thread.page(thread.serial, rows(460, 540), second);
    assert_eq!(shown(&thread), ids(460, 540));
}

#[test]
fn while_away_a_new_message_is_counted_but_neither_shown_nor_read() {
    let mut thread = jumped_to(100, rows(60, 140));
    thread.viewer.at_bottom = true;
    thread.message(row(NEWEST + 1));
    thread.message(row(NEWEST - 5));
    thread.read();
    assert_eq!(shown(&thread), ids(60, 140));
    assert_eq!(thread.chat["unread"], 1);
    assert!(!thread.calls.contains(&Call::MarkRead));
}

#[test]
fn a_message_that_comes_while_the_last_page_does_is_kept() {
    let mut thread = jumped_to(900, rows(860, 940));
    thread.newer();
    let kind = asked(&mut thread);
    thread.page(thread.serial, rows(940, 980), kind);
    thread.newer();
    let kind = asked(&mut thread);
    thread.message(row(NEWEST + 1));
    thread.page(thread.serial, rows(980, NEWEST), kind);
    assert!(!thread.away.newer);
    assert_eq!(shown(&thread), ids(860, NEWEST + 1));
    thread.message(row(NEWEST + 2));
    assert_eq!(shown(&thread), ids(860, NEWEST + 2));
}

#[test]
fn the_latest_opens_the_chat_at_its_end_again() {
    let mut thread = jumped_to(100, rows(60, 140));
    assert!(thread.latest());
    assert!(thread.calls.iter().any(|call| matches!(
        call,
        Call::Messages {
            before: 0,
            kind: PageKind::Opening,
            ..
        }
    )));
    assert!(!thread.away.newer && !thread.latest());
}

#[test]
fn a_message_not_sent_is_still_there_after_a_jump_and_back() {
    let mut thread = opened();
    let text = Outgoing::Text { preview: true };
    let failed = thread
        .expect(&words("not lost"), "", &text, NEWEST + 1)
        .unwrap();
    thread.go_to("100");
    let kind = asked(&mut thread);
    thread.page(thread.serial, rows(60, 140), kind);
    thread.not_sent(&failed);
    thread.latest();
    thread.page(thread.serial, rows(NEWEST - 39, NEWEST), PageKind::Opening);
    assert_eq!(shown(&thread).last(), Some(&failed));
    assert!(thread.unsent(&failed).is_some());
}

#[test]
fn sending_while_away_goes_to_the_end_and_shows_the_message_once() {
    let mut thread = jumped_to(100, rows(60, 140));
    let text = Outgoing::Text { preview: true };
    let mine = thread
        .expect(&words("on my way"), "", &text, NEWEST + 1)
        .unwrap();
    assert!(!thread.away.newer && thread.loading());
    thread.sent_as(&mine, &(NEWEST + 1).to_string());
    thread.page(
        thread.serial,
        rows(NEWEST - 38, NEWEST + 1),
        PageKind::Opening,
    );
    assert_eq!(shown(&thread), ids(NEWEST - 38, NEWEST + 1));
}

#[test]
fn a_message_that_comes_as_the_chat_opens_goes_after_those_listed() {
    let mut thread = Thread::new(object(&json!({"id": "trek"})), TimeZone::UTC);
    thread.open();
    thread.message(row(NEWEST + 1));
    thread.page(thread.serial, rows(NEWEST - 39, NEWEST), PageKind::Opening);
    assert_eq!(shown(&thread), ids(NEWEST - 39, NEWEST + 1));
}

#[test]
fn a_chat_that_runs_out_after_a_jump_asks_for_more_history_once() {
    let mut thread = jumped_to(3, rows(1, 43));
    assert!(!thread.more);
    assert!(thread.asked_phone);
    thread.history("trek");
    thread.older();
    let kind = asked(&mut thread);
    thread.page(thread.serial, rows(1, 1), kind);
    assert!(!thread.more && !thread.calls.contains(&Call::MoreHistory));
    assert_eq!(PAGE, 40);
}
