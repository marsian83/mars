use serde_json::json;

use super::Rig;
use super::at_account;
use super::at_confirm;
use super::at_keyboard;
use crate::input::Key;

#[test]
fn the_typed_word_must_match_in_capitals() {
    let mut rig = at_confirm(false);
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
    rig.type_text("erase");
    assert!(rig.text().contains("Type it in capitals: ERASE"));
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
    assert!(rig.text().contains("Type ERASE first."));
    for _ in 0..5 {
        rig.press(&Key::Backspace);
    }
    rig.type_text("ERASE");
    rig.press(&Key::Enter);
    let confirm = rig.last_sent();
    assert_eq!(confirm["t"], "confirm");
    assert_eq!(confirm["plan_id"], 7);
    assert_eq!(confirm["plan_digest"], "f00d");
    assert_eq!(confirm["typed"], "ERASE");
    assert_eq!(confirm["bitlocker_key_ack"], false);
}

#[test]
fn a_pasted_word_does_not_count() {
    let mut rig = at_confirm(false);
    rig.press(&Key::Paste("ERASE".to_owned()));
    assert!(rig.text().contains("Type the word. Pasting doesn't count."));
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
}

#[test]
fn bitlocker_needs_the_tick_as_well_as_the_word() {
    let mut rig = at_confirm(true);
    rig.type_text("ERASE");
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
    assert!(
        rig.text()
            .contains("Tick that you have the BitLocker recovery key first.")
    );
    rig.press(&Key::Tab);
    rig.press(&Key::Char(' '));
    assert!(
        rig.text()
            .contains("[x] I have Windows' BitLocker recovery key")
    );
    rig.press(&Key::Enter);
    let confirm = rig.last_sent();
    assert_eq!(confirm["typed"], "ERASE");
    assert_eq!(confirm["bitlocker_key_ack"], true);
}

#[test]
fn searching_keyboards_picks_the_first_match() {
    let mut rig = at_keyboard();
    rig.type_text("germ");
    rig.press(&Key::Enter);
    let answer = rig.last_sent();
    assert_eq!(answer["t"], "answer");
    assert_eq!(
        answer["answer"],
        json!({"kind": "keyboard", "layout": "de", "variant": "", "keymap": "de-latin1"})
    );
}

#[test]
fn arrows_move_the_pick_within_the_matches() {
    let mut rig = at_keyboard();
    rig.type_text("germ");
    rig.press(&Key::Down);
    rig.press(&Key::Enter);
    let answer = rig.last_sent();
    assert_eq!(answer["answer"]["variant"], "nodeadkeys");
    assert_eq!(answer["answer"]["keymap"], "de-latin1-nodeadkeys");
}

#[test]
fn a_search_with_no_match_keeps_the_last_pick() {
    let mut rig = at_keyboard();
    rig.type_text("zzz");
    rig.press(&Key::Enter);
    assert_eq!(rig.last_sent()["answer"]["layout"], "us");
}

#[test]
fn the_account_sends_the_user_then_the_computer_name() {
    let mut rig = at_account();
    rig.type_text("Alice Martin");
    let asked = rig.suggest("alice", "alice-mars");
    assert_eq!(asked["full_name"], "Alice Martin");
    rig.press(&Key::Tab);
    rig.press(&Key::Tab);
    rig.type_text("pw");
    rig.press(&Key::Tab);
    rig.type_text("pw");
    rig.press(&Key::Enter);
    let user = rig.accept();
    assert_eq!(user["answer"]["kind"], "user");
    assert_eq!(user["answer"]["name"], "alice");
    assert_eq!(user["answer"]["full_name"], "Alice Martin");
    let host = rig.last_sent();
    assert_eq!(
        host["answer"],
        json!({"kind": "hostname", "name": "alice-mars"})
    );
}

#[test]
fn enter_on_the_takeover_screen_sends_take_control() {
    let mut rig = Rig::connected();
    rig.hear(json!({"t": "control", "yours": false}));
    rig.hear(super::state("asking"));
    rig.press(&Key::Enter);
    let take = rig.last_sent();
    assert_eq!(take["t"], "take_control");
}
