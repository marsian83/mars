#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;

use common::{Core, LONG_WAIT, SHORT_WAIT, eventually, snap};
use mars_core_proto::Role;
use serde_json::json;

const STAYS_OPEN: &str = "sleep 5";
const CLOSES_SOON: &str = "sleep 1";

fn core_with_a_stand_in_window(name: &str, window: &str) -> (Core, PathBuf) {
    let bin =
        std::env::temp_dir().join(format!("mars-core-settings-{}-{name}", std::process::id()));
    common::remove_dir_if_present(&bin);
    std::fs::create_dir_all(&bin).unwrap();
    common::logging_script(&bin, "mars-ui", window);
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let core = Core::start_with(&["--modules", "settings"], &[("PATH", path.as_str())]);
    (core, bin)
}

#[test]
fn opening_settings_names_the_page_and_counts_the_opens() {
    let (core, bin) = core_with_a_stand_in_window("open", STAYS_OPEN);
    let mut client = core.client(Role::Ctl);
    client
        .call("settings.open", json!({"page": "activity"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        snap(&core.socket(), "settings.page"),
        json!({"page": "activity", "opens": 1})
    );
    client
        .call("settings.open", json!({"page": "theme"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        snap(&core.socket(), "settings.page"),
        json!({"page": "theme", "opens": 2})
    );
    client.call("settings.open", json!({})).unwrap().unwrap();
    assert_eq!(
        snap(&core.socket(), "settings.page"),
        json!({"page": "", "opens": 3})
    );
    common::remove_dir_if_present(&bin);
}

#[test]
fn opening_settings_on_a_row_names_the_row() {
    let (core, bin) = core_with_a_stand_in_window("row", STAYS_OPEN);
    let mut client = core.client(Role::Ctl);
    client
        .call(
            "settings.open",
            json!({"page": "windows", "row": "Throw windows"}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        snap(&core.socket(), "settings.page"),
        json!({"page": "windows", "row": "Throw windows", "opens": 1})
    );
    common::remove_dir_if_present(&bin);
}

#[test]
fn opening_settings_on_an_app_names_the_app() {
    let (core, bin) = core_with_a_stand_in_window("app", STAYS_OPEN);
    let mut client = core.client(Role::Ctl);
    let asked = json!({"page": "apps", "app": "pad.desktop", "row": "Open at login"});
    client.call("settings.open", asked).unwrap().unwrap();
    assert_eq!(
        snap(&core.socket(), "settings.page"),
        json!({"page": "apps", "app": "pad.desktop", "row": "Open at login", "opens": 1})
    );
    common::remove_dir_if_present(&bin);
}

#[test]
fn a_toggle_forgets_the_place_so_no_later_window_reveals_it() {
    let (core, bin) = core_with_a_stand_in_window("toggle", STAYS_OPEN);
    let mut client = core.client(Role::Ctl);
    client
        .call(
            "settings.open",
            json!({"page": "windows", "row": "Throw windows", "app": "pad.desktop"}),
        )
        .unwrap()
        .unwrap();
    client.call("settings.toggle", json!({})).unwrap().unwrap();
    assert_eq!(
        snap(&core.socket(), "settings.page"),
        json!({"page": "windows", "opens": 1})
    );
    common::remove_dir_if_present(&bin);
}

#[test]
fn a_window_that_ends_takes_its_page_with_it() {
    let (core, bin) = core_with_a_stand_in_window("ends", CLOSES_SOON);
    let mut client = core.client(Role::Ctl);
    client
        .call("settings.open", json!({"page": "windows"}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "settings.page") == json!({})
    });
    common::remove_dir_if_present(&bin);
}

#[test]
fn search_finds_a_row_by_the_words_people_type() {
    let prefix =
        std::env::temp_dir().join(format!("mars-core-settings-{}-prefix", std::process::id()));
    common::remove_dir_if_present(&prefix);
    let share = prefix.join("share/mars");
    std::fs::create_dir_all(&share).unwrap();
    let index = json!([
        {"page": "windows", "title": "Windows", "words": []},
        {"page": "windows", "title": "Throw windows", "words": ["fling"]},
        {"page": "region", "title": "Date & Language", "words": []},
        {"page": "region", "title": "Time zone", "words": ["timezone"]},
    ]);
    std::fs::write(share.join("settings-index.json"), index.to_string()).unwrap();
    let core = Core::start_with(
        &["--modules", "settings"],
        &[("MARS_PREFIX", prefix.to_str().unwrap())],
    );
    let mut client = core.client(Role::Ctl);
    let found = client
        .call("settings.search", json!({"query": "Timezone"}))
        .unwrap()
        .unwrap();
    let results = found["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["page"], "region");
    assert_eq!(results[0]["page_name"], "Date & Language");
    assert_eq!(results[0]["title"], "Time zone");
    assert_eq!(results[0]["row"], "Time zone");
    common::remove_dir_if_present(&prefix);
}

#[test]
fn the_front_door_forwards_the_settings_page() {
    let (core, bin) = core_with_a_stand_in_window("front", STAYS_OPEN);
    let door = UnixDatagram::unbound().unwrap();
    door.send_to(b"open\0settings\0activity", core.front())
        .unwrap();
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "settings.page") == json!({"page": "activity", "opens": 1})
    });
    door.send_to(b"open\0settings\0sound", core.front())
        .unwrap();
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "settings.page") == json!({"page": "sound", "opens": 2})
    });
    door.send_to(b"open\0settings", core.front()).unwrap();
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "settings.page") == json!({"page": "", "opens": 3})
    });
    common::remove_dir_if_present(&bin);
}

fn open_and_generation(window: &serde_json::Value) -> (bool, u64) {
    (
        window["open"].as_bool().unwrap_or(false),
        window["generation"].as_u64().unwrap_or(0),
    )
}

#[test]
fn the_window_state_follows_the_settings_process() {
    let (core, bin) = core_with_a_stand_in_window("window", CLOSES_SOON);
    assert_eq!(
        snap(&core.socket(), "settings.window"),
        json!({"open": false, "generation": 0})
    );
    let mut client = core.client(Role::Ctl);
    client.call("settings.open", json!({})).unwrap().unwrap();
    let window = snap(&core.socket(), "settings.window");
    assert_eq!(open_and_generation(&window), (true, 1));
    assert!(window["pid"].is_u64(), "{window}");
    eventually(LONG_WAIT, || {
        open_and_generation(&snap(&core.socket(), "settings.window")) == (false, 2)
    });
    client.call("settings.open", json!({})).unwrap().unwrap();
    assert_eq!(
        open_and_generation(&snap(&core.socket(), "settings.window")),
        (true, 3),
        "a window that ended and a new one never read as the same"
    );
    common::remove_dir_if_present(&bin);
}
