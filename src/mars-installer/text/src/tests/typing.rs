use serde_json::Value;
use serde_json::json;

use super::Rig;
use super::at_account;
use super::at_confirm;
use super::at_confirm_of;
use super::at_keyboard;
use super::at_passphrase;
use super::plan;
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
fn a_plan_that_asks_only_for_the_tick_keeps_the_focus_on_it() {
    let mut free = plan("ERASE", true);
    free["plan"]["typed_word"] = Value::Null;
    let mut rig = at_confirm_of(free);
    assert!(rig.text().contains("Space Tick"));
    rig.press(&Key::Tab);
    rig.press(&Key::Char(' '));
    assert!(
        rig.text()
            .contains("[x] I have Windows' BitLocker recovery key")
    );
    rig.press(&Key::Enter);
    let confirm = rig.last_sent();
    assert_eq!(confirm["typed"], "");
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
    rig.type_text("Alice Example");
    let asked = rig.suggest("alice", "alice-mars");
    assert_eq!(asked["full_name"], "Alice Example");
    rig.press(&Key::Tab);
    rig.press(&Key::Tab);
    rig.type_text("pw");
    rig.press(&Key::Tab);
    rig.type_text("pw");
    rig.press(&Key::Enter);
    let user = rig.accept();
    assert_eq!(user["answer"]["kind"], "user");
    assert_eq!(user["answer"]["name"], "alice");
    assert_eq!(user["answer"]["full_name"], "Alice Example");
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

fn strength(rig: &mut Rig, weak: bool, untypable: &[usize]) {
    let check = rig
        .take_sent()
        .into_iter()
        .rev()
        .find(|sent| sent["t"] == "check_passphrase")
        .expect("the passphrase was measured");
    rig.hear(
        json!({"t": "passphrase_strength", "id": check["id"], "score": 1, "weak": weak,
                    "feedback": [], "untypable": untypable}),
    );
}

fn typed_passphrase(text: &str) -> Rig {
    let mut rig = at_passphrase();
    rig.take_sent();
    rig.press(&Key::Char(' '));
    rig.type_text(text);
    rig.press(&Key::Tab);
    rig.type_text(text);
    for _ in 0..2 {
        rig.flow.tick(super::wall());
    }
    rig
}

#[test]
fn a_weak_login_password_as_passphrase_asks_again_and_says_it_was_accepted_weak() {
    let mut rig = at_passphrase();
    strength(&mut rig, true, &[]);
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
    assert!(rig.text().contains("could guess a weak passphrase"));
    rig.press(&Key::Enter);
    assert_eq!(
        rig.last_sent()["answer"],
        json!({"kind": "disk_passphrase_same_as_login", "accept_weak": true})
    );
}

#[test]
fn a_weak_untypable_passphrase_shows_both_warnings_and_accepts_both() {
    let mut rig = typed_passphrase("pässwörd");
    let check = rig.take_sent().pop().unwrap();
    assert_eq!(check["value"], "pässwörd");
    rig.sent.push(check);
    strength(&mut rig, true, &[1, 5]);
    rig.press(&Key::Enter);
    let text = rig.text();
    assert!(text.contains("could guess a weak passphrase"));
    assert!(text.contains("2 characters can't be typed at the start screen"));
    rig.press(&Key::Enter);
    let answer = rig.last_sent()["answer"].clone();
    assert_eq!(answer["value"], "pässwörd");
    assert_eq!(answer["accept_weak"], true);
    assert_eq!(answer["accept_untypable"], true);
}

#[test]
fn a_warning_shown_right_after_typing_stays_until_the_second_enter() {
    let mut rig = typed_passphrase("violet");
    strength(&mut rig, true, &[]);
    rig.press(&Key::Backspace);
    rig.press(&Key::Char('t'));
    rig.press(&Key::Enter);
    for _ in 0..2 {
        rig.flow.tick(super::wall());
    }
    assert!(rig.text().contains("could guess a weak passphrase"));
    rig.press(&Key::Enter);
    assert_eq!(rig.last_sent()["answer"]["accept_weak"], true);
}

#[test]
fn only_the_condition_shown_is_accepted() {
    let mut rig = typed_passphrase("correct horse ü");
    strength(&mut rig, false, &[14]);
    rig.press(&Key::Enter);
    assert!(!rig.text().contains("weak passphrase"));
    rig.press(&Key::Enter);
    let answer = rig.last_sent()["answer"].clone();
    assert_eq!(answer["accept_weak"], false);
    assert_eq!(answer["accept_untypable"], true);
}

#[test]
fn a_kept_passphrase_of_its_own_goes_on_without_sending() {
    let mut rig = typed_passphrase("correct horse battery");
    strength(&mut rig, false, &[]);
    rig.press(&Key::Enter);
    assert_eq!(rig.accept()["answer"]["kind"], "disk_passphrase");
    rig.hear(json!({"t": "state_patch", "patch": {
        "answers": {"disk_passphrase": {"state": "valid"}}, "passphrase_same_as_login": false}}));
    assert!(rig.text().contains("Save your recovery key"));
    rig.press(&Key::Escape);
    assert!(rig.text().contains("Lock the disk"));
    rig.press(&Key::Enter);
    assert!(rig.take_sent().iter().all(|sent| sent["t"] != "answer"));
    assert!(rig.text().contains("Save your recovery key"));
}

#[test]
fn a_login_password_the_start_screen_cannot_type_is_not_offered() {
    let mut rig = at_passphrase();
    strength(&mut rig, false, &[2]);
    assert!(
        rig.text()
            .contains("Your password has characters the start screen can't type.")
    );
    rig.press(&Key::Enter);
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
}
