use serde_json::json;

use super::asked::{self, Asked, Reconciled, Row};
use super::change::{self, Change, Choice, Phase};
use super::meaning::{self, Reach};

fn change(group: &str, at: i64) -> Change {
    Change {
        group: group.to_string(),
        at,
    }
}

fn asked_with(rows: &[(&str, Change, Phase)]) -> Asked {
    let mut asked = Asked::default();
    for (prompt, change, phase) in rows {
        asked.add(Row {
            prompt: (*prompt).to_string(),
            change: change.clone(),
            phase: *phase,
        });
    }
    asked
}

#[test]
fn reads_what_the_root_side_writes() {
    let waiting = change::waiting(r#"[{"at": 1765290000, "group": "docker"}]"#).unwrap();
    assert_eq!(waiting, [change("docker", 1_765_290_000)]);
    assert_eq!(waiting[0].at_ms(), 1_765_290_000_000);
    assert!(change::waiting("").unwrap().is_empty());
    assert!(change::waiting("\n").unwrap().is_empty());
    assert!(change::waiting("{}").is_err());
    assert!(change::waiting(r#"[{"group": "docker"}]"#).is_err());
}

#[test]
fn only_confirm_and_undo_are_answers() {
    assert_eq!(Choice::named("confirm"), Some(Choice::Confirm));
    assert_eq!(Choice::named("undo"), Some(Choice::Undo));
    assert_eq!(Choice::named("keep"), None);
    assert_eq!(Choice::named("undo docker"), None);
    assert_eq!(Choice::Undo.word(), "undo");
    assert_eq!(Choice::Confirm.while_asking_root(), Phase::Confirming);
    assert_eq!(Choice::Confirm.answered().wire(), "confirmed");
    assert_eq!(Choice::Undo.answered(), Phase::Removed);
}

#[test]
fn groups_that_reach_the_whole_computer_or_watch_you_are_grave() {
    for group in ["wheel", "docker", "libvirt", "disk", "input", "root"] {
        assert_eq!(meaning::of(group).reach, Reach::WholeComputer, "{group}");
    }
    for group in ["video", "adm", "systemd-journal", "wireshark", "audio"] {
        assert_eq!(meaning::of(group).reach, Reach::WatchesYou, "{group}");
        assert!(meaning::of(group).reach.is_grave());
    }
    assert!(!meaning::of("network").reach.is_grave());
    assert_eq!(
        meaning::of("input").words,
        "Reads every key you type, passwords included, and can type into any window"
    );
}

#[test]
fn an_unknown_group_gets_the_plain_line() {
    let meaning = meaning::of("plugdev");
    assert_eq!(
        meaning.words,
        "Whatever the group “plugdev” may use on this computer"
    );
    assert!(!meaning.reach.is_grave());
}

#[test]
fn a_new_change_is_asked_and_one_no_longer_waiting_goes() {
    let mut asked = asked_with(&[
        ("p1", change("docker", 10), Phase::Asking),
        ("p2", change("input", 11), Phase::Failed),
        ("p3", change("adm", 9), Phase::Failed),
    ]);
    let reconciled = asked.reconciled(&[change("input", 11), change("video", 12)]);
    assert_eq!(
        reconciled,
        Reconciled {
            gone: vec!["p1".to_string(), "p3".to_string()],
            new: vec![change("video", 12)],
        }
    );
}

#[test]
fn answered_rows_stay_until_put_away_and_a_later_change_to_the_same_group_is_asked_again() {
    let mut asked = asked_with(&[
        ("p1", change("docker", 10), Phase::Removed),
        ("p2", change("input", 11), Phase::Confirmed),
        ("p3", change("video", 12), Phase::Undoing),
    ]);
    let reconciled = asked.reconciled(&[change("docker", 20)]);
    assert!(reconciled.gone.is_empty());
    assert_eq!(reconciled.new, [change("docker", 20)]);
}

#[test]
fn a_row_set_aside_comes_back_once_the_waiting_list_changes() {
    let waiting = [change("docker", 10)];
    let mut asked = Asked::default();
    assert_eq!(asked.reconciled(&waiting).new, waiting);
    asked.add(Row {
        prompt: "p1".to_string(),
        change: change("docker", 10),
        phase: Phase::Failed,
    });
    asked.set_aside("p1");
    assert!(asked.row("p1").is_none());
    assert_eq!(asked.reconciled(&waiting), Reconciled::default());
    let grown = [change("docker", 10), change("input", 11)];
    assert_eq!(asked.reconciled(&grown).new, grown);
}

#[test]
fn a_row_set_aside_stays_aside_while_others_are_answered() {
    let mut asked = Asked::default();
    let both = [change("docker", 10), change("input", 11)];
    assert_eq!(asked.reconciled(&both).new, both);
    asked.add(Row {
        prompt: "p1".to_string(),
        change: change("docker", 10),
        phase: Phase::Failed,
    });
    asked.set_aside("p1");
    assert!(asked.reconciled(&[change("docker", 10)]).new.is_empty());
    assert!(asked.reconciled(&[]).new.is_empty());
    let again = [change("docker", 10)];
    assert_eq!(asked.reconciled(&again).new, again);
}

#[test]
fn notes_say_only_what_is_certain() {
    assert_eq!(asked::note(Phase::Asking), None);
    assert_eq!(asked::note(Phase::Failed), None);
    assert_eq!(
        asked::note(Phase::Confirmed),
        Some("Confirmed. Your account keeps this access.")
    );
    assert_eq!(
        asked::note(Phase::Removed),
        Some("Removed. Anything already started with it keeps it until you log out.")
    );
}

#[test]
fn a_row_carries_the_words_core_made() {
    assert_eq!(
        asked::fields(&change("docker", 2)),
        json!({
            "group": "docker",
            "title": "Your account was added to “docker”",
            "meaning": "Runs containers, which is full control of this computer without a password",
            "grave": true,
            "at": 2000,
            "phase": "asking",
            "note": null,
            "error": null,
        })
    );
}
