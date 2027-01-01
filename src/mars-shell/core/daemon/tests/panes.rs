#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::path::Path;

use common::{Core, LONG_WAIT, eventually, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::{Value, json};

fn set_pref(ui: &mut Client, key: &str, value: &Value) {
    ui.call("ui.pref.set", json!({"key": key, "value": value}))
        .unwrap()
        .unwrap();
}

fn saved_in(file: &Path) -> Option<Value> {
    fs::read_to_string(file)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
}

#[test]
fn a_save_never_changes_the_old_file_in_place() {
    let core = Core::start(&["--modules", "setup"]);
    let mut ui = core.client(Role::Ui);
    let file = core.dir.join("state/mars/panes.json");
    set_pref(&mut ui, "panes.files.side", &json!(260));
    eventually(LONG_WAIT, || saved_in(&file).is_some());
    let old = core.dir.join("old-panes.json");
    fs::hard_link(&file, &old).unwrap();
    set_pref(&mut ui, "panes.files.side", &json!(280));
    eventually(LONG_WAIT, || {
        saved_in(&file) == Some(json!({"files.side": 280}))
    });
    assert_eq!(saved_in(&old), Some(json!({"files.side": 260})));
}

#[test]
fn a_save_that_failed_is_tried_again_at_the_next_change_of_any_pref() {
    let core = Core::start(&["--modules", "setup"]);
    let mut ui = core.client(Role::Ui);
    let file = core.dir.join("state/mars/panes.json");
    fs::create_dir_all(&file).unwrap();
    set_pref(&mut ui, "panes.files.side", &json!(260));
    eventually(LONG_WAIT, || core.log().contains("saving "));
    fs::remove_dir(&file).unwrap();
    set_pref(&mut ui, "media.lyrics_open", &json!(true));
    eventually(LONG_WAIT, || {
        saved_in(&file) == Some(json!({"files.side": 260}))
    });
}

#[test]
fn pane_widths_are_kept_in_panes_json_and_null_brings_the_default_back() {
    let mut core = Core::start(&["--modules", "setup"]);
    let mut ui = core.client(Role::Ui);
    for (key, value) in [
        ("panes.files.side", json!(260)),
        ("panes.inbox.side", json!(300)),
        ("media.lyrics_open", json!(true)),
    ] {
        set_pref(&mut ui, key, &value);
    }
    let file = core.dir.join("state/mars/panes.json");
    let saved = || saved_in(&file);
    eventually(LONG_WAIT, || {
        saved() == Some(json!({"files.side": 260, "inbox.side": 300}))
    });

    set_pref(&mut ui, "panes.inbox.side", &Value::Null);
    eventually(LONG_WAIT, || saved() == Some(json!({"files.side": 260})));

    drop(ui);
    core.restart();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "ui.prefs") == json!({"panes.files.side": 260})
    });
}
