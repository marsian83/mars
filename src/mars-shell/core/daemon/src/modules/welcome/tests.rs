use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::progress::{Greeting, NOTES_MOST, Progress, Stage};
use super::rows::{self, Found, Now, Row, RowId, RowState};
use super::showing::Showing;
use super::trying::{self, TryKey, Trying};
use crate::modules::input::CopilotKey;

fn at_stage(stage: Stage) -> Progress {
    Progress {
        stage,
        ..Progress::finished()
    }
}

fn screen(surfaces: &[&str], settings_open: bool, page: &Value) -> Showing {
    Showing::from_topics(
        Some(&json!({"surfaces": surfaces, "ui": true})),
        Some(&json!({"open": settings_open, "generation": 1})),
        Some(page),
    )
}

fn nothing_shown() -> Showing {
    screen(&[], false, &json!({}))
}

fn linked(devices: &Value) -> Value {
    json!({"present": true, "devices": devices})
}

fn supported_reader() -> Value {
    json!({"reader": "supported", "usb": "1c7a:05a5", "listed": true})
}

fn states(rows: &[Row]) -> Vec<(RowId, RowState)> {
    rows.iter().map(|row| (row.id, row.state)).collect()
}

#[test]
fn a_finished_welcome_stays_quiet() {
    let progress = Progress::finished();
    assert_eq!(progress.greeting(2), Greeting::Quiet);
}

#[test]
fn the_file_setup_sh_writes_is_the_first_stage() {
    let written: Progress = serde_json::from_str("{\"stage\":\"first\"}").unwrap();
    assert_eq!(written, at_stage(Stage::First));
}

#[test]
fn the_first_stage_opens_the_welcome_and_closing_it_moves_on() {
    let mut progress = at_stage(Stage::First);
    assert_eq!(progress.greeting(2), Greeting::OpenWelcome);
    progress.closed(2);
    assert_eq!(progress.stage, Stage::After);
    progress.closed(1);
    assert_eq!(progress.stage, Stage::After);
}

#[test]
fn closing_with_nothing_left_finishes_the_welcome() {
    let mut first = at_stage(Stage::First);
    first.closed(0);
    assert_eq!(first.stage, Stage::Finished);
    let mut after = at_stage(Stage::After);
    after.closed(0);
    assert_eq!(after.stage, Stage::Finished);
}

#[test]
fn closing_never_brings_a_finished_welcome_back() {
    let mut progress = at_stage(Stage::Finished);
    progress.closed(2);
    assert_eq!(progress.stage, Stage::Finished);
}

#[test]
fn later_logins_note_while_something_is_left_and_under_three_notes() {
    let mut progress = at_stage(Stage::After);
    assert_eq!(progress.greeting(2), Greeting::Note { left: 2 });
    progress.notes = NOTES_MOST;
    assert_eq!(progress.greeting(2), Greeting::Quiet);
}

#[test]
fn a_login_with_nothing_left_yet_stays_quiet_and_never_finishes() {
    let progress = at_stage(Stage::After);
    assert_eq!(progress.greeting(0), Greeting::Quiet);
    assert_eq!(progress.stage, Stage::After);
}

#[test]
fn a_finished_welcome_remembers_nothing() {
    let mut finished = at_stage(Stage::Finished);
    finished.remember_done(RowId::Phone);
    assert!(finished.done.is_empty());
    let mut after = at_stage(Stage::After);
    after.remember_done(RowId::Phone);
    assert_eq!(after.done, BTreeSet::from([RowId::Phone]));
}

#[test]
fn the_saved_file_keeps_its_words() {
    let mut progress = at_stage(Stage::After);
    progress.hidden.insert(RowId::Fingerprint);
    progress.tried.insert(TryKey::Shortcuts);
    progress.notes = 1;
    progress.done.insert(RowId::Phone);
    let written = serde_json::to_value(&progress).unwrap();
    assert_eq!(
        written,
        json!({"stage": "after", "hidden": ["fingerprint"], "tried": ["shortcuts"], "notes": 1,
            "done": ["phone"]})
    );
    assert_eq!(
        serde_json::from_value::<Progress>(written).unwrap(),
        progress
    );
}

#[test]
fn rows_show_only_where_they_apply() {
    let absent = json!({"present": false, "devices": []});
    let no_reader = json!({"reader": "none", "listed": false});
    assert!(rows::found(Some(&absent), Some(&no_reader), None).is_empty());
    let unsupported = json!({"reader": "unsupported", "listed": true});
    assert!(rows::found(None, Some(&unsupported), None).is_empty());
    let found = rows::found(Some(&linked(&json!([]))), Some(&supported_reader()), None);
    let ids: Vec<RowId> = found.iter().map(|found| found.id).collect();
    assert_eq!(ids, [RowId::Phone, RowId::Fingerprint]);
}

#[test]
fn a_paired_device_or_a_print_is_done_with_its_name() {
    let link = linked(&json!([{"key": "k", "name": "Alice's phone", "link": "wifi"}]));
    let fingerprint =
        json!({"read": true, "prints": [{"slot": "0", "name": "Right thumb", "named": true}]});
    let found = rows::found(Some(&link), Some(&supported_reader()), Some(&fingerprint));
    assert_eq!(
        found,
        [
            Found {
                id: RowId::Phone,
                now: Now::Done {
                    detail: Some("Linked to Alice's phone.".into())
                }
            },
            Found {
                id: RowId::Fingerprint,
                now: Now::Done {
                    detail: Some("Right thumb added.".into())
                }
            },
        ]
    );
}

#[test]
fn prints_count_only_once_the_page_was_read() {
    let unread = json!({"read": false, "prints": [{"slot": "0", "name": "Right thumb"}]});
    let found = rows::found(None, Some(&supported_reader()), Some(&unread));
    assert_eq!(found[0].now, Now::Todo);
}

#[test]
fn pairing_or_adding_a_print_is_busy_until_it_ends() {
    let pairing = json!({"present": true, "devices": [], "pairing": {"rows": [], "ended": ""}});
    let declined =
        json!({"present": true, "devices": [], "pairing": {"rows": [], "ended": "declined"}});
    let setup = json!({"present": true, "devices": [], "setup": {"state": "starting"}});
    let busy = |link: &Value| rows::found(Some(link), None, None)[0].now.clone();
    assert_eq!(busy(&pairing), Now::Busy);
    assert_eq!(busy(&declined), Now::Todo);
    assert_eq!(busy(&setup), Now::Busy);
    let adding = json!({"read": true, "prints": [], "enrol": {"phase": "scanning"}});
    let failed = json!({"read": true, "prints": [], "enrol": {"phase": "failed"}});
    let enrol = |fingerprint: &Value| {
        rows::found(None, Some(&supported_reader()), Some(fingerprint))[0]
            .now
            .clone()
    };
    assert_eq!(enrol(&adding), Now::Busy);
    assert_eq!(enrol(&failed), Now::Todo);
}

fn recorded_key() -> CopilotKey {
    CopilotKey::parsed(r#"{"version":1,"device":"kbd","press":[125,42,193],"holds":true}"#)
        .expect("a whole record")
}

fn dictation(setup: &Value) -> Option<Now> {
    rows::dictation_found(Some(setup), Some(&recorded_key())).map(|found| found.now)
}

#[test]
fn dictation_shows_only_with_a_copilot_key_and_enough_memory() {
    let off = json!({"state": "off", "share": null, "message": null});
    let unsupported = json!({"state": "unsupported", "share": null, "message": null});
    assert_eq!(dictation(&off), Some(Now::Todo));
    assert_eq!(dictation(&unsupported), None);
    assert_eq!(rows::dictation_found(Some(&off), None), None);
    assert_eq!(rows::dictation_found(None, Some(&recorded_key())), None);
}

#[test]
fn dictation_is_busy_while_it_installs_and_done_once_ready() {
    let installing = json!({"state": "installing", "share": 0.4, "message": null});
    let failed = json!({"state": "failed", "share": null, "message": "It failed."});
    let ready = json!({"state": "ready", "share": null, "message": null});
    assert_eq!(dictation(&installing), Some(Now::Busy));
    assert_eq!(dictation(&failed), Some(Now::Todo));
    assert_eq!(
        dictation(&ready),
        Some(Now::Done {
            detail: Some("Ready. Hold the Copilot key and talk.".into())
        })
    );
}

fn github(account: &Value) -> Option<Now> {
    rows::github_found(Some(account)).map(|found| found.now)
}

#[test]
fn github_shows_only_while_gh_is_installed() {
    let signed_out = json!({"installed": true, "signed_in": false});
    assert_eq!(github(&signed_out), Some(Now::Todo));
    assert_eq!(
        github(&json!({"installed": false, "signed_in": false})),
        None
    );
    assert_eq!(rows::github_found(None), None);
}

#[test]
fn github_is_busy_while_signing_in_and_done_once_signed_in() {
    let waiting_for_the_code = json!({"installed": true, "signed_in": false, "signing_in": {}});
    let code_shown = json!({"installed": true, "signed_in": false,
        "signing_in": {"code": "ABCD-1234", "url": "https://github.com/login/device"}});
    let failed = json!({"installed": true, "signed_in": false,
        "failed": "The code ran out. Try again."});
    let signed_in = json!({"installed": true, "signed_in": true, "login": "alice"});
    assert_eq!(github(&waiting_for_the_code), Some(Now::Busy));
    assert_eq!(github(&code_shown), Some(Now::Busy));
    assert_eq!(github(&failed), Some(Now::Todo));
    assert_eq!(
        github(&signed_in),
        Some(Now::Done {
            detail: Some("Signed in as alice.".into())
        })
    );
}

#[test]
fn a_github_row_serializes_under_its_id() {
    let found = [Found {
        id: RowId::GitHub,
        now: Now::Todo,
    }];
    let none = BTreeSet::new();
    let listed = rows::rows(&found, &none, &none);
    assert_eq!(
        serde_json::to_value(&listed[0]).unwrap(),
        json!({"id": "github", "state": "todo"})
    );
}

#[test]
fn rows_left_count_what_is_neither_done_nor_hidden() {
    let found = [
        Found {
            id: RowId::Phone,
            now: Now::Busy,
        },
        Found {
            id: RowId::Fingerprint,
            now: Now::Todo,
        },
    ];
    let none = BTreeSet::new();
    let all = rows::rows(&found, &none, &none);
    assert_eq!(
        states(&all),
        [
            (RowId::Phone, RowState::Busy),
            (RowId::Fingerprint, RowState::Todo)
        ]
    );
    assert_eq!(rows::left(&all), 2);
    let hidden = BTreeSet::from([RowId::Fingerprint]);
    let with_hidden = rows::rows(&found, &hidden, &none);
    assert_eq!(with_hidden[1].state, RowState::Hidden);
    assert_eq!(rows::left(&with_hidden), 1);
    let remembered = BTreeSet::from([RowId::Phone]);
    let with_remembered = rows::rows(&found, &hidden, &remembered);
    assert_eq!(
        states(&with_remembered),
        [
            (RowId::Phone, RowState::Done),
            (RowId::Fingerprint, RowState::Hidden)
        ]
    );
    assert_eq!(rows::left(&with_remembered), 0);
}

#[test]
fn a_row_done_now_wins_over_hidden_and_says_how() {
    let found = [Found {
        id: RowId::Phone,
        now: Now::Done {
            detail: Some("Linked to Bob's tablet.".into()),
        },
    }];
    let hidden = BTreeSet::from([RowId::Phone]);
    let all = rows::rows(&found, &hidden, &BTreeSet::new());
    assert_eq!(all[0].state, RowState::Done);
    assert_eq!(
        serde_json::to_value(&all[0]).unwrap(),
        json!({"id": "phone", "state": "done", "detail": "Linked to Bob's tablet."})
    );
    assert_eq!(rows::done_now(&found).collect::<Vec<_>>(), [RowId::Phone]);
}

#[test]
fn a_try_is_tried_once_its_thing_opens_and_ends_when_it_closes() {
    let before = nothing_shown();
    let asked = Trying::asked(TryKey::Launcher, &before);
    assert!(!asked.opened);
    let opened = screen(&["bar", "launcher"], false, &json!({}));
    let step = trying::after_change(Some(asked), true, &before.change_to(&opened));
    assert_eq!(step.tried, Some(TryKey::Launcher));
    assert_eq!(
        step.trying,
        Some(Trying {
            key: TryKey::Launcher,
            opened: true
        })
    );
    let closed = screen(&["bar"], false, &json!({}));
    let ended = trying::after_change(step.trying, true, &opened.change_to(&closed));
    assert_eq!(ended.trying, None);
    assert_eq!(ended.tried, None);
}

#[test]
fn another_thing_opening_leaves_the_try_waiting() {
    let before = nothing_shown();
    let asked = Trying::asked(TryKey::Overview, &before);
    let lens = screen(&["lens"], false, &json!({}));
    let step = trying::after_change(Some(asked), true, &before.change_to(&lens));
    assert_eq!(step.trying, Some(asked));
    assert_eq!(step.tried, None);
}

#[test]
fn asking_while_the_thing_shows_counts_at_once() {
    let shown = screen(&["overview"], false, &json!({}));
    assert!(Trying::asked(TryKey::Overview, &shown).opened);
    assert!(!Trying::asked(TryKey::Shortcuts, &shown).opened);
}

#[test]
fn keys_pressed_while_the_welcome_shows_are_a_try() {
    let before = nothing_shown();
    let lens = screen(&["lens"], false, &json!({}));
    let step = trying::after_change(None, true, &before.change_to(&lens));
    assert_eq!(step.tried, Some(TryKey::Lens));
    let closed_welcome = trying::after_change(None, false, &before.change_to(&lens));
    assert_eq!(closed_welcome.trying, None);
    assert_eq!(closed_welcome.tried, None);
}

#[test]
fn the_shortcuts_page_opens_with_each_new_ask_and_closes_with_the_window() {
    let before = screen(&[], false, &json!({"page": "shortcuts", "opens": 3}));
    let asked = Trying::asked(TryKey::Shortcuts, &before);
    let reopened = screen(&[], true, &json!({"page": "shortcuts", "opens": 4}));
    let step = trying::after_change(Some(asked), true, &before.change_to(&reopened));
    assert_eq!(step.tried, Some(TryKey::Shortcuts));
    let other_page = screen(&[], true, &json!({"page": "activity", "opens": 5}));
    assert!(reopened.change_to(&other_page).opened.is_empty());
    let window_closed = screen(&[], false, &json!({"page": "activity", "opens": 5}));
    let ended = trying::after_change(step.trying, true, &other_page.change_to(&window_closed));
    assert_eq!(ended.trying, None);
}

#[test]
fn the_note_counts_what_is_left_and_opens_on_a_click() {
    let one = super::note::finish_setting_up(1);
    assert_eq!(one["body"], "1 thing left, about a minute.");
    assert_eq!(one["answer_to"], "welcome.note");
    assert_eq!(one["actions"][0], json!(["default", "Open"]));
    let two = super::note::finish_setting_up(2);
    assert_eq!(two["summary"], "Finish setting up");
    assert_eq!(two["body"], "2 things left, about a minute.");
}

#[test]
fn the_welcome_is_open_while_its_panel_shows() {
    assert!(!nothing_shown().welcome_shows());
    assert!(screen(&["bar", "welcome"], false, &json!({})).welcome_shows());
}
