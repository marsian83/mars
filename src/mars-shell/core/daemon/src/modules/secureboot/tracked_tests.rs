use serde_json::{Value, json};

use super::firmware::Firmware;
use super::root_half::EnrollFailure;
use super::state::{Seen, State, StateRead};
use super::tracked::{self, Tracked};
use crate::mailbox::CmdError;

fn read_failed() -> Result<StateRead, CmdError> {
    Err(CmdError::new("failed", "Secure Boot didn't answer.".into()))
}

const KEYS_IN_UNSIGNED: &str = "Secure Boot wasn't turned on: the keys went in, but /efi/EFI/mars/mars.efi isn't signed. Don't restart until it is.";
const UPDATING: &str =
    "Secure Boot wasn't turned on: an update is running; try again when it finishes.";

fn turning_on_failed() -> Result<(), EnrollFailure> {
    Err(CmdError::new(
        "failed",
        "Secure Boot wasn't turned on: the firmware refused the keys.".into(),
    )
    .into())
}

fn keys_in_unsigned() -> Result<(), EnrollFailure> {
    Err(EnrollFailure {
        error: CmdError::new("failed", KEYS_IN_UNSIGNED.into()),
        keys_in: true,
    })
}

fn refused_for_an_update() -> Result<(), EnrollFailure> {
    Err(CmdError::new("failed", UPDATING.into()).into())
}

fn denied() -> Result<(), EnrollFailure> {
    Err(CmdError::denied("not allowed".into()).into())
}

fn left_unfinished(tracked: &mut Tracked) {
    read_in(tracked, State::SetupMode);
    tracked.enroll_started();
    tracked.enroll_done(&keys_in_unsigned(), Ok(found_unfinished(State::Pending)));
}

fn seen(state: State) -> Seen {
    Seen {
        state,
        other_os: false,
        unfinished: false,
        sbctl: true,
    }
}

fn found_unfinished(state: State) -> StateRead {
    StateRead {
        firmware: with_secure_boot(),
        seen: Some(Seen {
            unfinished: true,
            ..seen(state)
        }),
    }
}

fn read_unfinished(tracked: &mut Tracked, state: State) {
    assert!(tracked.read_now());
    assert!(!tracked.read_done(Ok(found_unfinished(state))));
}

fn with_secure_boot() -> Firmware {
    Firmware {
        secure_boot: Some(false),
        ..Firmware::default()
    }
}

fn found(state: State) -> StateRead {
    StateRead {
        firmware: with_secure_boot(),
        seen: Some(seen(state)),
    }
}

fn read_in(tracked: &mut Tracked, state: State) {
    assert!(tracked.read_now());
    assert!(!tracked.read_done(Ok(found(state))));
}

#[test]
fn nothing_is_read_until_asked_and_unread_shows_no_row() {
    let unread = Tracked::default().published();
    assert_eq!(
        (unread["read"].clone(), unread["applies"].clone()),
        (json!(false), json!(false))
    );
    let without = Tracked::of(Ok(Firmware::default())).published();
    assert_eq!(
        (without["read"].clone(), without["applies"].clone()),
        (json!(true), json!(false))
    );
}

#[test]
fn reads_wait_while_turning_on() {
    let mut tracked = Tracked::default();
    tracked.enroll_started();
    assert!(!tracked.read_now());
    tracked.enroll_done(&Ok(()), Ok(found(State::Pending)));
    assert!(tracked.read_now());
}

#[test]
fn a_read_asked_during_a_read_runs_once_after_it() {
    let mut tracked = Tracked::default();
    read_in(&mut tracked, State::Off);
    assert!(tracked.read_now());
    assert!(!tracked.read_now());
    assert!(!tracked.read_now());
    assert!(tracked.read_done(Ok(found(State::Off))));
    assert!(!tracked.read_done(Ok(found(State::Off))));
}

#[test]
fn reads_asked_during_the_first_read_are_that_read() {
    let mut tracked = Tracked::default();
    assert!(tracked.read_now());
    assert!(!tracked.read_now());
    assert!(!tracked.read_done(Ok(found(State::Off))));
}

#[test]
fn turning_on_drops_a_read_asked_again() {
    let mut tracked = Tracked::default();
    read_in(&mut tracked, State::SetupMode);
    assert!(tracked.read_now());
    assert!(!tracked.read_now());
    tracked.enroll_started();
    tracked.enroll_done(&Ok(()), Ok(found(State::Pending)));
    assert!(tracked.read_now());
}

#[test]
fn a_failed_read_keeps_the_last_state_and_says_why() {
    let mut tracked = Tracked::default();
    read_in(&mut tracked, State::SetupMode);
    assert!(tracked.read_now());
    assert!(!tracked.read_done(read_failed()));
    let shown = tracked.published();
    assert_eq!(shown["applies"], json!(true));
    assert_eq!(shown["state"], json!("setup_mode"));
    assert_eq!(shown["unavailable"], json!("Secure Boot didn't answer."));
    read_in(&mut tracked, State::SetupMode);
    assert_eq!(tracked.published()["unavailable"], Value::Null);
}

#[test]
fn a_failed_read_after_turning_on_keeps_the_state_and_the_failure() {
    let mut tracked = Tracked::default();
    read_in(&mut tracked, State::SetupMode);
    tracked.enroll_started();
    tracked.enroll_done(&turning_on_failed(), read_failed());
    let shown = tracked.published();
    assert_eq!(shown["state"], json!("setup_mode"));
    assert_eq!(shown["enrolling"], json!(false));
    assert_eq!(
        shown["message"],
        json!("Secure Boot wasn't turned on: the firmware refused the keys.")
    );
    assert_eq!(shown["unavailable"], json!("Secure Boot didn't answer."));
}

#[test]
fn a_dismissed_password_leaves_no_message() {
    let mut tracked = Tracked::default();
    read_in(&mut tracked, State::SetupMode);
    tracked.enroll_started();
    tracked.enroll_done(&denied(), Ok(found(State::SetupMode)));
    assert_eq!(tracked.published()["message"], Value::Null);
}

#[test]
fn a_failure_after_the_keys_went_in_outlasts_nobody_following() {
    let mut tracked = Tracked::default();
    left_unfinished(&mut tracked);
    let shown = tracked.published();
    assert_eq!(shown["state"], json!("pending"));
    assert_eq!(shown["message"], json!(KEYS_IN_UNSIGNED));
    assert_eq!(shown["unfinished"], json!(true));
    tracked.unfollowed();
    read_unfinished(&mut tracked, State::Pending);
    let shown = tracked.published();
    assert_eq!(shown["message"], json!(KEYS_IN_UNSIGNED));
    assert_eq!(shown["unfinished"], json!(true));
}

#[test]
fn a_failure_after_the_keys_went_in_goes_when_the_state_moves() {
    let mut tracked = Tracked::default();
    left_unfinished(&mut tracked);
    read_in(&mut tracked, State::On);
    let shown = tracked.published();
    assert_eq!(shown["message"], Value::Null);
    assert_eq!(shown["unfinished"], json!(false));
}

#[test]
fn a_failure_after_the_keys_went_in_goes_once_a_later_turning_on_finishes() {
    let mut tracked = Tracked::default();
    left_unfinished(&mut tracked);
    tracked.enroll_started();
    tracked.enroll_done(&denied(), Ok(found_unfinished(State::Pending)));
    assert_eq!(tracked.published()["unfinished"], json!(true));
    tracked.enroll_started();
    tracked.enroll_done(&Ok(()), Ok(found(State::Pending)));
    let shown = tracked.published();
    assert_eq!(shown["message"], Value::Null);
    assert_eq!(shown["unfinished"], json!(false));
}

#[test]
fn a_later_refusal_shows_over_it_until_nobody_follows() {
    let mut tracked = Tracked::default();
    left_unfinished(&mut tracked);
    tracked.enroll_started();
    tracked.enroll_done(
        &refused_for_an_update(),
        Ok(found_unfinished(State::Pending)),
    );
    let shown = tracked.published();
    assert_eq!(shown["message"], json!(UPDATING));
    assert_eq!(shown["unfinished"], json!(true));
    tracked.unfollowed();
    assert_eq!(tracked.published()["message"], json!(KEYS_IN_UNSIGNED));
}

#[test]
fn the_message_goes_when_nobody_follows_or_the_state_moves() {
    let mut tracked = Tracked::default();
    read_in(&mut tracked, State::SetupMode);
    tracked.enroll_started();
    tracked.enroll_done(&turning_on_failed(), Ok(found(State::SetupMode)));
    read_in(&mut tracked, State::SetupMode);
    assert_ne!(tracked.published()["message"], Value::Null);
    tracked.unfollowed();
    assert_eq!(tracked.published()["message"], Value::Null);
    tracked.enroll_started();
    tracked.enroll_done(&turning_on_failed(), Ok(found(State::SetupMode)));
    read_in(&mut tracked, State::Pending);
    assert_eq!(tracked.published()["message"], Value::Null);
}

#[test]
fn a_turning_on_that_stopped_says_so_and_reads_again() {
    let mut tracked = Tracked::default();
    read_in(&mut tracked, State::SetupMode);
    tracked.enroll_started();
    assert!(tracked.enroll_stopped());
    let shown = tracked.published();
    assert_eq!(shown["enrolling"], json!(false));
    assert_eq!(shown["message"], json!(tracked::ENROLL_STOPPED));
    assert_eq!(shown["state"], json!("setup_mode"));
}

#[test]
fn whether_the_firmware_opens_its_settings_is_published_from_the_start() {
    let opens = Firmware {
        secure_boot: Some(false),
        opens_setup: true,
        ..Firmware::default()
    };
    let shown = Tracked::of(Ok(opens)).published();
    assert_eq!(
        (shown["read"].clone(), shown["firmware_setup"].clone()),
        (json!(false), json!(true))
    );
    let closed = Firmware {
        secure_boot: Some(false),
        ..Firmware::default()
    };
    assert_eq!(
        Tracked::of(Ok(closed)).published()["firmware_setup"],
        json!(false)
    );
}

#[test]
fn a_firmware_unreadable_at_start_is_a_failed_read_that_reads_again_when_asked() {
    let unreadable = Err(CmdError::new(
        "failed",
        "Secure Boot couldn't be checked: the firmware's SecureBoot variable couldn't be read."
            .into(),
    ));
    let mut tracked = Tracked::of(unreadable);
    let shown = tracked.published();
    assert_eq!(
        (shown["read"].clone(), shown["applies"].clone()),
        (json!(true), json!(false))
    );
    assert_ne!(shown["unavailable"], Value::Null);
    assert_eq!(tracked.firmware(), None);
    assert!(!tracked.lacks_secure_boot());
    assert!(tracked.read_now());
    let opens = Firmware {
        opens_setup: true,
        ..with_secure_boot()
    };
    assert!(!tracked.read_done(Ok(StateRead {
        firmware: opens,
        seen: Some(seen(State::SetupMode)),
    })));
    let shown = tracked.published();
    assert_eq!(shown["unavailable"], Value::Null);
    assert_eq!(shown["state"], json!("setup_mode"));
    assert_eq!(shown["firmware_setup"], json!(true));
    assert_eq!(tracked.firmware(), Some(opens));
}

#[test]
fn a_firmware_found_without_secure_boot_is_never_read_again() {
    let mut tracked = Tracked::default();
    assert!(tracked.read_now());
    assert!(!tracked.read_done(Ok(StateRead {
        firmware: Firmware::default(),
        seen: None,
    })));
    assert!(tracked.lacks_secure_boot());
    assert!(!tracked.read_now());
    assert!(Tracked::of(Ok(Firmware::default())).lacks_secure_boot());
}

#[test]
fn unfinished_comes_from_the_helpers_status_without_a_failure_in_memory() {
    let mut tracked = Tracked::default();
    read_unfinished(&mut tracked, State::SwitchOff);
    let shown = tracked.published();
    assert_eq!(shown["unfinished"], json!(true));
    assert_eq!(shown["message"], Value::Null);
    read_in(&mut tracked, State::SwitchOff);
    assert_eq!(tracked.published()["unfinished"], json!(false));
}

#[test]
fn the_failures_words_go_once_the_status_says_finished_and_dont_come_back() {
    let mut tracked = Tracked::default();
    left_unfinished(&mut tracked);
    read_in(&mut tracked, State::Pending);
    let shown = tracked.published();
    assert_eq!(shown["unfinished"], json!(false));
    assert_eq!(shown["message"], Value::Null);
    read_unfinished(&mut tracked, State::Pending);
    let shown = tracked.published();
    assert_eq!(shown["unfinished"], json!(true));
    assert_eq!(shown["message"], Value::Null);
}

#[test]
fn a_keys_in_failure_the_status_doesnt_bear_out_shows_neither_words_nor_unfinished() {
    let mut tracked = Tracked::default();
    read_in(&mut tracked, State::SetupMode);
    tracked.enroll_started();
    tracked.enroll_done(&keys_in_unsigned(), Ok(found(State::Pending)));
    let shown = tracked.published();
    assert_eq!(shown["unfinished"], json!(false));
    assert_eq!(shown["message"], Value::Null);
}

#[test]
fn whether_sbctl_is_installed_is_published_from_the_status() {
    let mut tracked = Tracked::default();
    assert!(tracked.read_now());
    assert!(!tracked.read_done(Ok(StateRead {
        firmware: with_secure_boot(),
        seen: Some(Seen {
            sbctl: false,
            ..seen(State::SwitchOff)
        }),
    })));
    let shown = tracked.published();
    assert_eq!(
        (shown["applies"].clone(), shown["sbctl"].clone()),
        (json!(true), json!(false))
    );
    read_in(&mut tracked, State::SwitchOff);
    assert_eq!(tracked.published()["sbctl"], json!(true));
}
