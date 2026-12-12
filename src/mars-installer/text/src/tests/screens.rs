use serde_json::Value;
use serde_json::json;

use super::RECOVERY_KEY;
use super::Rig;
use super::at_account;
use super::at_confirm;
use super::at_keyboard;
use super::at_passphrase;
use super::at_recovery;
use super::at_review;
use super::at_zone;
use super::secure_boot_on;
use crate::input::Key;
use crate::look::Look;

fn row_with<'screen>(screen: &'screen [String], text: &str) -> (usize, &'screen str) {
    screen
        .iter()
        .enumerate()
        .find(|(_, row)| row.contains(text))
        .map_or_else(
            || panic!("no row shows {text:?}:\n{}", screen.join("\n")),
            |(at, row)| (at, row.as_str()),
        )
}

#[test]
fn hello_greets_in_the_language_and_offers_install_at_the_bottom() {
    let rig = Rig::windows_laptop();
    let screen = rig.screen(Look::FULL);
    assert_eq!(screen.len(), 24);
    assert!(screen[0].starts_with("  Install Mars"));
    assert_eq!(row_with(&screen, "Welcome to Mars").0, 2);
    assert!(
        row_with(&screen, "Language: < English (US) >")
            .1
            .starts_with('>')
    );
    let footer = &screen[23];
    assert!(footer.contains("Arrows Language"));
    assert!(footer.trim_end().ends_with("Enter Install Mars"));
}

#[test]
fn the_disk_screen_lists_refused_options_with_their_reasons() {
    let mut rig = Rig::windows_laptop();
    rig.press(&Key::Enter);
    rig.accept();
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Where should Mars go?").0, 2);
    row_with(
        &screen,
        "This computer has one disk: the Example NVMe 1TB, 1000 GB.",
    );
    row_with(&screen, "( ) Beside Windows 11");
    row_with(
        &screen,
        "Windows' drive is locked with BitLocker, so it can't be shrunk.",
    );
    assert!(
        row_with(&screen, "(*) Erase the whole disk")
            .1
            .starts_with('>')
    );
    row_with(
        &screen,
        "Windows 11 and every file on it are erased. Mars gets all 1000 GB.",
    );
    row_with(&screen, "[x] Encrypt Mars");
    assert!(screen[0].contains("• · ·"));
    assert!(screen[23].contains("Esc Back"));
    assert!(screen[23].trim_end().ends_with("Enter Continue"));
}

#[test]
fn confirm_names_what_is_lost_and_asks_for_the_word() {
    let rig = at_confirm(false);
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Erase the Example NVMe 1TB?").0, 2);
    row_with(&screen, "Everything on it is erased. This can't be undone.");
    row_with(&screen, "Erased for good");
    row_with(&screen, "Windows 11  105 MB");
    row_with(&screen, "Recovery  786 MB");
    row_with(&screen, "Mars gets 1000 GB · encrypted");
    row_with(&screen, "Type ERASE to erase the Example NVMe 1TB");
    row_with(&screen, "Back leaves the disk as it is.");
    assert!(
        screen[23]
            .trim_end()
            .ends_with("Enter Erase disk and install")
    );
}

#[test]
fn confirm_follows_the_plan_not_the_option_picked_on_the_disk_screen() {
    let mut rig = at_confirm(false);
    let mut shrink = super::plan("SHRINK", false);
    shrink["plan"]["lost"] = json!([]);
    shrink["plan"]["partitions"][0]["size_bytes"] = json!(400_000_000_000_u64);
    shrink["plan"]["beside"] = json!({
        "boot": {"kind": "own_esp"}, "neighbours": [], "kept": [],
        "shrink": {"partition": 3, "partuuid": "p3", "path": "/dev/nvme0n1p3", "fs": "ntfs",
                   "start_bytes": 0, "old_size_bytes": 999_293_976_576_u64,
                   "new_fs_bytes": 600_000_000_000_u64, "new_size_bytes": 600_000_000_000_u64,
                   "checked_superblock": null}});
    rig.hear(shrink);
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Make room beside Windows 11?").0, 2);
    row_with(&screen, "Windows 11 shrinks from 999 GB to 600 GB");
    row_with(&screen, "Mars gets 400 GB · encrypted");
    row_with(&screen, "Type SHRINK to shrink Windows 11");
}

#[test]
fn confirm_shows_the_bitlocker_tick_only_when_the_plan_asks() {
    let without = at_confirm(false).text();
    assert!(!without.contains("BitLocker recovery key"));
    let with = at_confirm(true).text();
    assert!(with.contains("[ ] I have Windows' BitLocker recovery key"));
    assert!(with.contains("Tab Tick"));
}

#[test]
fn the_keyboard_screen_suggests_layouts_and_searches_as_you_type() {
    let mut rig = at_keyboard();
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Which keyboard do you have?").0, 2);
    row_with(&screen, "Suggested  Search shows all 5 layouts");
    row_with(&screen, "(*) English (US)  US");
    assert!(row_with(&screen, "/ Search layouts").1.starts_with('>'));
    assert!(!screen[23].contains("Esc Back"));
    rig.type_text("germ");
    let screen = rig.screen(Look::FULL);
    row_with(&screen, "2 matches  of 5 layouts");
    row_with(&screen, "(*) German  DE");
    row_with(&screen, "( ) German (no dead keys)  DE");
}

#[test]
fn the_account_screen_derives_the_names_and_hides_the_password() {
    let mut rig = at_account();
    rig.type_text("Alice Martin");
    let asked = rig.suggest("alice", "alice-mars");
    assert_eq!(asked["full_name"], "Alice Martin");
    rig.press(&Key::Tab);
    rig.press(&Key::Tab);
    rig.type_text("secret");
    let screen = rig.screen(Look::FULL);
    row_with(&screen, "> Alice Martin");
    row_with(&screen, "> alice");
    row_with(&screen, "Your files go in /home/alice");
    row_with(&screen, "> ••••••");
    row_with(
        &screen,
        "This computer will be called alice-mars on your network.",
    );
    assert!(!rig.text().contains("secret"));
}

#[test]
fn the_passphrase_screen_shows_the_measured_strength() {
    let mut rig = at_passphrase();
    let check = rig.last_sent();
    assert_eq!(
        check,
        json!({"id": check["id"], "t": "check_passphrase", "same_as_login": true})
    );
    rig.hear(
        json!({"t": "passphrase_strength", "id": check["id"], "score": 1, "weak": true,
                    "feedback": ["use_a_few_words"], "untypable": []}),
    );
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Lock the disk").0, 2);
    row_with(&screen, "the English (US) keyboard.");
    row_with(&screen, "[x] Use my password");
    row_with(&screen, "■□□□ Weak");
    row_with(&screen, "Use a few words, and avoid common phrases.");
}

#[test]
fn the_recovery_key_shows_as_text_and_as_a_code_beside_it() {
    let mut rig = at_recovery();
    assert!(rig.text().contains("Making your key…"));
    rig.hear(json!({"t": "recovery_key", "key": RECOVERY_KEY}));
    let screen = rig.screen(Look::FULL);
    row_with(&screen, "hvnrjfeb-dkcultgi-rbnvhcdf-ltjeuigk");
    row_with(&screen, "fdhcvnbr-kgtliejd-bvncfhrd-uitkljge");
    row_with(&screen, "[ ] I saved this key somewhere other");
    assert!(screen[2].trim_end().ends_with('█'));
    let plain = rig.screen(Look::PLAIN);
    assert!(plain.iter().all(|row| row.is_ascii()));
    assert!(!plain.iter().any(|row| row.contains('#')));
    row_with(&plain, "hvnrjfeb-dkcultgi-rbnvhcdf-ltjeuigk");
}

#[test]
fn a_recovery_key_no_longer_needed_lets_continue_go_on() {
    let mut rig = at_recovery();
    rig.take_sent();
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
    assert_eq!(row_with(&rig.screen(Look::FULL), "Where are you?").0, 2);
}

#[test]
fn a_reply_for_a_step_that_was_left_changes_nothing() {
    let mut rig = at_review();
    rig.press(&Key::Enter);
    let finish = rig.last_sent();
    let failure = failure("verify_failed", "write_image", &["retry"]);
    rig.hear(json!({"t": "state_patch", "patch": {"phase": "failed", "failure": failure}}));
    rig.hear(
        json!({"t": "reply", "id": finish["id"], "refused": {"code": "answers_missing",
                    "needs": [{"need": "answer", "kind": "timezone"}]}}),
    );
    assert_eq!(
        row_with(&rig.screen(Look::FULL), "Mars couldn't finish copying").0,
        2
    );
}

#[test]
fn the_zone_screen_tells_the_time_where_it_thinks_you_are() {
    let mut rig = at_zone();
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Where are you?").0, 2);
    row_with(&screen, "It's 08:05 on Tuesday 8 December in New York.");
    row_with(&screen, "(*) New York, United States  08:05 · UTC−5");
    row_with(&screen, "( ) Chicago, United States");
    rig.type_text("utc+1");
    assert!(rig.text().contains("(*) Berlin, Germany  14:05 · UTC+1"));
}

#[test]
fn review_lists_every_answer_with_the_disk_locked() {
    let mut rig = at_review();
    rig.hear(answers_held());
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Check your answers").0, 2);
    row_with(&screen, "Disk             Whole disk");
    row_with(&screen, "Set when you confirmed the disk");
    row_with(&screen, "Keyboard         English (US)");
    row_with(&screen, "Account          Alice Martin (alice)");
    row_with(&screen, "Disk passphrase  Same as your password");
    row_with(&screen, "Time zone        New York (UTC−5)");
    row_with(&screen, "Look             Nord");
    assert!(screen[23].trim_end().ends_with("Enter Install"));
}

#[test]
fn with_secure_boot_on_review_and_ready_say_to_turn_it_off() {
    const REVIEW_NOTE: &str = "Secure Boot is on, and the installed Mars can't start while it is.";
    const READY_NOTE: &str = "Before Mars can start, turn off Secure Boot";
    let mut rig = at_review();
    rig.hear(answers_held());
    assert!(!rig.text().contains(REVIEW_NOTE));
    rig.hear(secure_boot_on());
    row_with(&rig.screen(Look::FULL), REVIEW_NOTE);
    rig.press(&Key::Enter);
    rig.accept();
    rig.hear(json!({"t": "state_patch", "patch": {"phase": "done"}}));
    let screen = rig.screen(Look::FULL);
    row_with(&screen, "Mars is ready");
    row_with(&screen, READY_NOTE);
}

fn answers_held() -> Value {
    json!({"t": "state_patch", "patch": {
        "answers": {"keyboard": {"state": "valid"}, "user": {"state": "valid"},
                    "hostname": {"state": "valid"}, "disk_passphrase": {"state": "valid"},
                    "timezone": {"state": "valid"}, "theme": {"state": "valid"}},
        "passphrase_same_as_login": true,
        "answer_values": {"keyboard": {"layout": "us", "variant": ""},
                          "user": {"name": "alice", "full_name": "Alice Martin"},
                          "hostname": "alice-mars", "zone": "America/New_York",
                          "theme": "nord"}}})
}

#[test]
fn review_shows_what_the_engine_holds_not_the_forms() {
    let mut rig = at_review();
    let screen = rig.screen(Look::FULL);
    row_with(&screen, "Keyboard         Not answered yet");
    row_with(&screen, "Account          Not answered yet");
    rig.hear(json!({"t": "state_patch", "patch": {
        "answers": {"timezone": {"state": "invalid", "problems": ["unknown_zone"]}},
        "answer_values": {"zone": "Europe/Berlin"}}}));
    assert!(!rig.text().contains("Berlin"));
}

#[test]
fn back_discards_unsent_edits_and_the_page_refills_from_the_engine() {
    let mut rig = at_review();
    rig.hear(answers_held());
    rig.hear(json!({"t": "state_patch", "patch": {"needs": []}}));
    rig.press(&Key::Escape);
    rig.press(&Key::Escape);
    assert_eq!(row_with(&rig.screen(Look::FULL), "Where are you?").0, 2);
    rig.type_text("berlin");
    assert!(rig.text().contains("(*) Berlin"));
    rig.press(&Key::Escape);
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
    assert_eq!(row_with(&rig.screen(Look::FULL), "Where are you?").0, 2);
    assert!(rig.text().contains("(*) New York"));
}

#[test]
fn review_names_only_valid_answers_and_falls_back_to_the_recorded_id() {
    let mut rig = at_review();
    rig.hear(json!({"t": "state_patch", "patch": {
        "answers": {"keyboard": {"state": "valid"}, "theme": {"state": "valid"}},
        "answer_values": {"keyboard": {"layout": "xx", "variant": ""},
                          "zone": "America/New_York", "theme": "unlisted"}}}));
    let screen = rig.screen(Look::FULL);
    row_with(&screen, "Keyboard         xx");
    row_with(&screen, "Time zone        Not answered yet");
    row_with(&screen, "Look             unlisted");
}

#[test]
fn back_clears_the_secrets_typed_on_the_page_left() {
    let mut rig = at_account();
    rig.type_text("Alice Martin");
    rig.suggest("alice", "alice-mars");
    rig.press(&Key::Tab);
    rig.press(&Key::Tab);
    rig.type_text("pw");
    assert!(!rig.flow.account().password.is_empty());
    rig.press(&Key::Escape);
    assert_eq!(
        row_with(&rig.screen(Look::FULL), "Which keyboard do you have?").0,
        2
    );
    assert!(rig.flow.account().password.is_empty());
}

#[test]
fn a_kept_account_continues_without_the_password_again() {
    let mut rig = at_review();
    rig.hear(answers_held());
    rig.press(&Key::Down);
    rig.press(&Key::Down);
    rig.press(&Key::Char(' '));
    assert_eq!(
        row_with(&rig.screen(Look::FULL), "Who will use this computer?").0,
        2
    );
    assert!(rig.text().contains("Alice Martin"));
    assert!(rig.flow.account().password.is_empty());
    rig.press(&Key::Enter);
    assert!(rig.take_sent().iter().all(|sent| sent["t"] != "answer"));
    assert_eq!(row_with(&rig.screen(Look::FULL), "Lock the disk").0, 2);
}

#[test]
fn an_edited_account_needs_the_password_again() {
    let mut rig = at_review();
    rig.hear(answers_held());
    rig.press(&Key::Down);
    rig.press(&Key::Down);
    rig.press(&Key::Char(' '));
    for _ in 0..3 {
        rig.press(&Key::BackTab);
    }
    rig.type_text("a");
    for _ in 0..4 {
        rig.press(&Key::Enter);
    }
    assert!(rig.take_sent().iter().all(|sent| sent["t"] != "answer"));
    assert_eq!(
        row_with(&rig.screen(Look::FULL), "Who will use this computer?").0,
        2
    );
}

#[test]
fn the_login_password_is_cleared_once_the_engine_takes_it() {
    let rig = at_passphrase();
    assert!(rig.flow.account().password.is_empty());
    assert!(rig.flow.account().repeat.is_empty());
}

fn failure(code: &str, step: &str, actions: &[&str]) -> Value {
    json!({"code": code, "step": step,
           "disk_effect": {"t": "changed_safely", "changes": [
               {"t": "partition_table_written", "disk": "/dev/nvme0n1"}]},
           "detail": null, "actions": actions})
}

fn failed_at_keyboard(actions: &[&str]) -> Rig {
    let mut rig = at_keyboard();
    let failure = failure("verify_failed", "write_image", actions);
    rig.hear(json!({"t": "state_patch", "patch": {"phase": "failed", "failure": failure}}));
    rig
}

#[test]
fn a_failed_copy_offers_retry_and_saving_the_log() {
    let mut rig = failed_at_keyboard(&["retry", "cancel", "save_log"]);
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Mars couldn't finish copying").0, 2);
    let line = rig.text();
    assert!(
        line.contains(
            "What was copied doesn't match the USB stick. It stopped while copying Mars."
        )
    );
    row_with(&screen, "Your answers   Kept");
    row_with(&screen, "The partition table on /dev/nvme0n1 was written.");
    assert!(screen[23].contains("S Save the log"));
    assert!(screen[23].contains("Ctrl+X Cancel the install"));
    assert!(screen[23].trim_end().ends_with("Enter Retry"));
    rig.press(&Key::Char('s'));
    assert!(
        rig.text()
            .contains("Plug in a USB stick with room on it, then try again.")
    );
    assert_eq!(rig.last_sent()["t"], "rescan");
    rig.press(&Key::Enter);
    assert_eq!(rig.accept()["t"], "retry");
}

#[test]
fn after_a_retry_the_first_open_question_comes_back() {
    let mut rig = failed_at_keyboard(&["retry"]);
    rig.press(&Key::Enter);
    rig.accept();
    rig.hear(
        json!({"t": "state_patch", "patch": {"phase": "asking", "failure": null,
        "needs": [{"need": "answer", "kind": "timezone"}]}}),
    );
    assert_eq!(row_with(&rig.screen(Look::FULL), "Where are you?").0, 2);
}

#[test]
fn a_failure_offering_only_cancel_takes_enter_for_it() {
    let mut rig = failed_at_keyboard(&["cancel", "save_log"]);
    let footer = rig.screen(Look::FULL)[23].clone();
    assert!(!footer.contains("Ctrl+X"));
    assert!(footer.contains("S Save the log"));
    assert!(footer.trim_end().ends_with("Enter Cancel the install"));
    rig.press(&Key::Enter);
    assert_eq!(rig.last_sent()["t"], "cancel");
}

#[test]
fn ctrl_x_cancels_from_a_question_after_confirm_and_from_the_wait() {
    let mut rig = at_keyboard();
    assert!(rig.screen(Look::FULL)[23].contains("Ctrl+X Cancel the install"));
    rig.press(&Key::CancelInstall);
    assert!(rig.take_sent().is_empty());
    let screen = rig.screen(Look::FULL);
    row_with(
        &screen,
        "Stop installing and undo what was done to the disk?",
    );
    assert!(screen[23].trim_end().ends_with("Enter Cancel the install"));
    rig.press(&Key::Escape);
    assert!(rig.take_sent().is_empty());
    assert!(!rig.text().contains("Stop installing"));
    assert_eq!(
        row_with(&rig.screen(Look::FULL), "Which keyboard do you have?").0,
        2
    );
    rig.press(&Key::CancelInstall);
    rig.press(&Key::Enter);
    assert_eq!(rig.accept()["t"], "cancel");
    rig.hear(json!({"t": "state_patch", "patch": {"phase": "scanning"}}));
    assert_eq!(row_with(&rig.screen(Look::FULL), "Welcome to Mars").0, 2);
    let mut waiting = at_review();
    waiting.press(&Key::Enter);
    waiting.accept();
    waiting.hear(json!({"t": "state_patch", "patch": {"can_cancel": false}}));
    assert!(!waiting.screen(Look::FULL)[23].contains("Cancel"));
    waiting.press(&Key::CancelInstall);
    waiting.press(&Key::CancelInstall);
    assert!(waiting.take_sent().is_empty());
}

#[test]
fn a_second_ctrl_x_sends_the_cancel() {
    let mut rig = at_keyboard();
    rig.press(&Key::CancelInstall);
    rig.press(&Key::CancelInstall);
    assert_eq!(rig.accept()["t"], "cancel");
}

#[test]
fn a_log_saved_after_the_page_moved_still_says_so() {
    let mut rig = failed_at_keyboard(&["retry", "save_log"]);
    rig.hear(json!({"t": "log_targets", "targets": [
        {"device": "/dev/sdb1", "label": "STICK", "size_bytes": 16_000_000_000_u64, "fs": "vfat"}]}));
    rig.press(&Key::Char('s'));
    rig.press(&Key::Enter);
    let save = rig.last_sent();
    rig.press(&Key::Enter);
    rig.accept();
    rig.hear(
        json!({"t": "state_patch", "patch": {"phase": "asking", "failure": null,
        "needs": [{"need": "answer", "kind": "timezone"}]}}),
    );
    rig.hear(json!({"t": "reply", "id": save["id"]}));
    let screen = rig.screen(Look::FULL);
    assert_eq!(row_with(&screen, "Where are you?").0, 2);
    row_with(&screen, "Saved the log to STICK (16 GB).");
}

#[test]
fn a_failure_with_nothing_left_to_try_offers_power_off() {
    let mut rig = failed_at_keyboard(&["save_log"]);
    assert!(
        rig.screen(Look::FULL)[23]
            .trim_end()
            .ends_with("Enter Power off")
    );
    rig.press(&Key::CancelInstall);
    assert!(rig.take_sent().is_empty());
    rig.press(&Key::Enter);
    assert_eq!(rig.last_sent()["t"], "power_off");
}

#[test]
fn saving_the_log_offers_only_the_engine_targets() {
    let mut rig = failed_at_keyboard(&["save_log"]);
    rig.hear(json!({"t": "log_targets", "targets": [
        {"device": "/dev/sdb1", "label": "STICK", "size_bytes": 16_000_000_000_u64, "fs": "vfat"}]}));
    rig.press(&Key::Char('s'));
    row_with(&rig.screen(Look::FULL), "(*) STICK (16 GB)");
    rig.press(&Key::Enter);
    let save = rig.last_sent();
    assert_eq!(save["t"], "save_log");
    assert_eq!(save["to"], "/dev/sdb1");
}

#[test]
fn the_first_screen_offers_to_try_mars() {
    let mut rig = Rig::windows_laptop();
    assert!(rig.screen(Look::FULL)[23].contains("T Try Mars"));
    rig.press(&Key::Char('t'));
    assert_eq!(rig.last_sent()["t"], "try_mars");
}

#[test]
fn an_engine_of_another_version_stops_the_front_end() {
    let mut rig = Rig {
        flow: crate::app::Flow::new(super::catalog(), super::wall()),
        sent: Vec::new(),
    };
    rig.flow.connected();
    let hello = rig.last_sent();
    rig.hear(json!({"t": "reply", "id": hello["id"],
                    "refused": {"code": "proto_mismatch", "engine": 2}}));
    let screen = rig.screen(Look::FULL);
    row_with(&screen, "This window and the installer don't match.");
    rig.press(&Key::Enter);
    assert!(rig.take_sent().is_empty());
}

#[test]
fn a_watching_window_asks_before_taking_over() {
    let mut rig = Rig::connected();
    rig.hear(json!({"t": "control", "yours": false}));
    rig.hear(json!({"t": "state", "state": {
        "phase": "writing", "steps": {"write_image": {"state": "running", "progress": {"done": 3, "total": 4}},
                                      "format": {"state": "done"}},
        "answers": {}, "needs": [{"need": "answer", "kind": "timezone"}],
        "disk_effect": {"t": "untouched"}, "can_cancel": true, "critical": false,
        "finish_pressed": false, "medium": "passed", "shrink_checks": {},
        "passphrase_same_as_login": false}}));
    let screen = rig.screen(Look::FULL);
    assert_eq!(
        row_with(&screen, "Another installer window is open. Take over?").0,
        2
    );
    row_with(&screen, "Another window is installing Mars.");
    row_with(&screen, "Copying Mars");
    row_with(&screen, "75 %");
    assert!(screen[23].trim_end().ends_with("Enter Take over"));
    rig.press(&Key::Char('x'));
    assert!(rig.take_sent().is_empty());
    rig.press(&Key::Enter);
    let take = rig.accept();
    assert_eq!(take["t"], "take_control");
    rig.hear(json!({"t": "control", "yours": true}));
    assert_eq!(row_with(&rig.screen(Look::FULL), "Where are you?").0, 2);
}

#[test]
fn a_serial_console_gets_plain_ascii_on_every_screen() {
    let rig = Rig::blank_disk();
    let screen = rig.screen(Look::PLAIN);
    assert!(screen.iter().all(|row| row.is_ascii()));
    let confirm = at_confirm(true).screen(Look::PLAIN);
    assert!(confirm.iter().all(|row| row.is_ascii()));
    row_with(&confirm, "Mars gets 1000 GB . encrypted");
}
