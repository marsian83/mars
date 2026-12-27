#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process;

use common::Core;
use common::hyprland::{Hyprland, done_or_unheard};
use common::snap;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::Value;
use serde_json::json;

const TOPIC: &str = "accessibility";
const SET: &str = "accessibility.set";
const MOTION_RUNS_AGAIN: &str = "eval mars_run_again([[motion.lua]])";
const ZOOM_KEYS_RUN_AGAIN: &str = "eval mars_run_again([[bindings/zoom.lua]])";
const SPACED_BY_HAND: &str = "# mine\n[windows]\nspacing   =   \"roomy\"\n";

struct Home {
    folder: PathBuf,
    hyprland: Hyprland,
}

impl Home {
    fn new(name: &str) -> Home {
        let folder = format!("mars-core-accessibility-{}-{name}", process::id());
        let folder = common::scratch().join(folder);
        common::remove_dir_if_present(&folder);
        fs::create_dir_all(folder.join("mars")).unwrap();
        let hyprland = Hyprland::answering_ok(&folder.join("run"));
        Home { folder, hyprland }
    }

    fn with_settings(name: &str, settings: &str) -> Home {
        let home = Home::new(name);
        fs::write(home.settings_path(), settings).unwrap();
        home
    }

    fn settings_path(&self) -> PathBuf {
        self.folder.join("mars/settings.toml")
    }

    fn settings(&self) -> Option<String> {
        fs::read_to_string(self.settings_path()).ok()
    }

    fn core(&self) -> Core {
        let config = [("XDG_CONFIG_HOME", self.folder.to_str().unwrap())];
        Core::start_with(
            &["--modules", TOPIC],
            &[&config[..], &self.hyprland.env()].concat(),
        )
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        common::remove_dir_if_present(&self.folder);
    }
}

fn reduced(socket: &Path) -> Value {
    snap(socket, TOPIC)["reduce_motion"].take()
}

fn set(page: &mut Client, reduce_motion: bool) {
    let answer = page.call(SET, json!({"reduce_motion": reduce_motion}));
    done_or_unheard(answer.unwrap());
}

#[test]
fn off_is_the_default_and_a_start_writes_no_file() {
    let home = Home::new("default");
    let core = home.core();
    assert_eq!(reduced(&core.socket()), json!(false));
    assert_eq!(home.settings(), None);
}

#[test]
fn anything_but_true_in_the_file_reads_as_off_and_the_file_stays_as_it_is() {
    for (name, settings) in [
        ("text", "[accessibility]\nreduce_motion = \"yes\"\n"),
        ("number", "[accessibility]\nreduce_motion = 1\n"),
        ("not-a-table", "accessibility = true\n"),
        ("broken", "[accessibility\nreduce_motion = true\n"),
        ("elsewhere", "[windows]\nreduce_motion = true\n"),
    ] {
        let home = Home::with_settings(name, settings);
        let core = home.core();
        assert_eq!(reduced(&core.socket()), json!(false), "{name}");
        assert_eq!(home.settings().as_deref(), Some(settings), "{name}");
    }
}

#[test]
fn on_is_published_kept_across_a_restart_and_off_takes_the_key_away() {
    let home = Home::with_settings("kept", SPACED_BY_HAND);
    let mut core = home.core();
    let mut page = core.client(Role::Ctl);
    set(&mut page, true);
    assert_eq!(reduced(&core.socket()), json!(true));
    let on = home.settings().unwrap();
    assert!(on.starts_with(SPACED_BY_HAND), "{on}");
    assert!(on.contains("[accessibility]\nreduce_motion = true"), "{on}");
    core.restart();
    assert_eq!(reduced(&core.socket()), json!(true));
    let mut page = core.client(Role::Ctl);
    set(&mut page, false);
    assert_eq!(reduced(&core.socket()), json!(false));
    let off = home.settings().unwrap();
    assert!(off.starts_with(SPACED_BY_HAND), "{off}");
    assert!(!off.contains("reduce_motion"), "{off}");
}

#[test]
fn asking_for_what_is_already_so_writes_nothing() {
    let home = Home::with_settings("same", SPACED_BY_HAND);
    let core = home.core();
    let mut page = core.client(Role::Ctl);
    set(&mut page, false);
    assert_eq!(home.settings().as_deref(), Some(SPACED_BY_HAND));
    let missing = Home::new("same-missing");
    let core = missing.core();
    let mut page = core.client(Role::Ctl);
    set(&mut page, false);
    assert_eq!(missing.settings(), None);
}

#[test]
fn a_change_that_names_no_true_or_false_is_refused_and_changes_nothing() {
    let home = Home::with_settings("refused", SPACED_BY_HAND);
    let core = home.core();
    let mut page = core.client(Role::Ctl);
    for wrong in [
        json!({}),
        json!({"reduce_motion": "on"}),
        json!({"reduce_motion": 1}),
        json!({"reduce_motion": null}),
        json!({"zoom_keys": "on"}),
        json!({"same_sound": "on"}),
        json!({"reduce_motion": true, "zoom_keys": true}),
        json!({"loud": true}),
    ] {
        let refused = page.call(SET, wrong).unwrap().unwrap_err();
        assert_eq!(refused.code, "bad_request");
    }
    let unknown = page.call("accessibility.toggle", json!({})).unwrap();
    assert_eq!(unknown.unwrap_err().code, "unknown");
    assert_eq!(reduced(&core.socket()), json!(false));
    assert_eq!(home.settings().as_deref(), Some(SPACED_BY_HAND));
}

#[test]
fn a_file_that_cannot_be_read_is_left_alone_and_the_switch_stays_off() {
    let broken = "[windows\nspacing = \"roomy\"\n";
    let home = Home::with_settings("broken-set", broken);
    let core = home.core();
    let mut page = core.client(Role::Ctl);
    let failed = page
        .call(SET, json!({"reduce_motion": true}))
        .unwrap()
        .unwrap_err();
    assert_eq!(failed.code, "failed");
    assert_eq!(reduced(&core.socket()), json!(false));
    assert_eq!(home.settings().as_deref(), Some(broken));
}

#[test]
fn a_file_that_cannot_be_read_does_not_pass_for_off() {
    let broken = "[accessibility]\nreduce_motion = true\n[windows\n";
    let home = Home::with_settings("broken-off", broken);
    let core = home.core();
    let mut page = core.client(Role::Ctl);
    let failed = page
        .call(SET, json!({"reduce_motion": false}))
        .unwrap()
        .unwrap_err();
    assert_eq!(failed.code, "failed");
    assert_eq!(home.settings().as_deref(), Some(broken));
}

#[test]
fn hyprland_runs_the_motion_file_again_for_each_set_and_at_a_start_only_while_on() {
    let home = Home::new("hyprland");
    let mut core = home.core();
    assert_eq!(reduced(&core.socket()), json!(false));
    assert_eq!(home.hyprland.asked(), Vec::<String>::new());
    let mut page = core.client(Role::Ctl);
    set(&mut page, true);
    assert_eq!(home.hyprland.heard(1).len(), 1);
    core.restart();
    let mut page = core.client(Role::Ctl);
    set(&mut page, false);
    assert_eq!(home.hyprland.heard(3), [MOTION_RUNS_AGAIN; 3]);
}

#[test]
fn a_set_hyprland_refused_reaches_it_when_asked_again() {
    let home = Home::new("refused-once");
    let core = home.core();
    let mut page = core.client(Role::Ctl);
    home.hyprland.answers("error: busy");
    let failed = page
        .call(SET, json!({"reduce_motion": true}))
        .unwrap()
        .unwrap_err();
    assert_eq!(failed.code, "failed");
    home.hyprland.answers("ok");
    set(&mut page, true);
    assert_eq!(home.hyprland.heard(2), [MOTION_RUNS_AGAIN; 2]);
}

#[test]
fn a_choice_hyprland_did_not_hear_is_kept_and_said_to_have_failed() {
    let home = Home::new("no-hyprland");
    let core = Core::start_with(
        &["--modules", TOPIC],
        &[("XDG_CONFIG_HOME", home.folder.to_str().unwrap())],
    );
    let mut page = core.client(Role::Ctl);
    for key in ["reduce_motion", "zoom_keys"] {
        let failed = page.call(SET, json!({ (key): true })).unwrap().unwrap_err();
        assert_eq!(failed.code, "failed", "{key}");
        assert_eq!(snap(&core.socket(), TOPIC)[key], true);
        let kept = home.settings().unwrap();
        assert!(kept.contains(&format!("{key} = true")), "{kept}");
    }
}

#[test]
fn the_zoom_keys_are_a_choice_of_their_own_and_only_their_file_runs_again() {
    let home = Home::with_settings("zoom", "[accessibility]\nreduce_motion = true\n");
    let mut core = home.core();
    assert_eq!(home.hyprland.heard(1), [MOTION_RUNS_AGAIN]);
    let mut page = core.client(Role::Ctl);
    done_or_unheard(page.call(SET, json!({"zoom_keys": true})).unwrap());
    let both = json!({"reduce_motion": true, "reduce_transparency": false, "zoom_keys": true, "same_sound": false, "flash": false, "flash_colour": "yellow"});
    assert_eq!(snap(&core.socket(), TOPIC), both);
    assert_eq!(
        home.hyprland.heard(2),
        [MOTION_RUNS_AGAIN, ZOOM_KEYS_RUN_AGAIN]
    );
    core.restart();
    assert_eq!(snap(&core.socket(), TOPIC), both);
    let mut page = core.client(Role::Ctl);
    done_or_unheard(page.call(SET, json!({"zoom_keys": false})).unwrap());
    assert_eq!(
        home.hyprland.heard(4)[2..],
        [MOTION_RUNS_AGAIN, ZOOM_KEYS_RUN_AGAIN],
        "a start leaves the keys to Hyprland, which read the file itself"
    );
    assert_eq!(
        home.settings().unwrap(),
        "[accessibility]\nreduce_motion = true\n"
    );
}

#[test]
fn the_same_sound_is_kept_across_a_restart_and_is_no_matter_for_hyprland() {
    let home = Home::with_settings("same-sound", SPACED_BY_HAND);
    let mut core = home.core();
    for on in [true, false] {
        let mut page = core.client(Role::Ctl);
        page.call(SET, json!({ "same_sound": on }))
            .unwrap()
            .unwrap();
        assert_eq!(snap(&core.socket(), TOPIC)["same_sound"], on);
        core.restart();
        assert_eq!(snap(&core.socket(), TOPIC)["same_sound"], on);
        assert_eq!(home.settings().unwrap().contains("same_sound = true"), on);
    }
    assert!(home.settings().unwrap().starts_with(SPACED_BY_HAND));
    assert_eq!(home.hyprland.asked(), Vec::<String>::new());
}

#[test]
fn the_flash_and_its_colour_are_kept_and_what_is_usual_leaves_no_key() {
    let home = Home::with_settings("flash", SPACED_BY_HAND);
    let mut core = home.core();
    let mut page = core.client(Role::Ctl);
    for asked in [json!({"flash": true}), json!({"flash_colour": "blue"})] {
        page.call(SET, asked).unwrap().unwrap();
    }
    let kept = home.settings().unwrap();
    assert!(kept.starts_with(SPACED_BY_HAND), "{kept}");
    assert!(kept.contains("flash = true"), "{kept}");
    assert!(kept.contains("flash_colour = \"blue\""), "{kept}");
    core.restart();
    let state = snap(&core.socket(), TOPIC);
    assert_eq!(state["flash"], true);
    assert_eq!(state["flash_colour"], "blue");
    let mut page = core.client(Role::Ctl);
    for asked in [json!({"flash": false}), json!({"flash_colour": "yellow"})] {
        page.call(SET, asked).unwrap().unwrap();
    }
    assert!(!home.settings().unwrap().contains("flash"));
}

#[test]
fn a_colour_nobody_can_pick_reads_as_yellow() {
    let home = Home::with_settings("red", "[accessibility]\nflash_colour = \"red\"\n");
    let core = home.core();
    assert_eq!(snap(&core.socket(), TOPIC)["flash_colour"], "yellow");
}
