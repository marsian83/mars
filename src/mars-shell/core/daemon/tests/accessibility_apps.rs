#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;
use std::time::Duration;

use common::hyprland::{Hyprland, done_or_unheard};
use common::{Core, calls, logging_script, snap};
use mars_core_proto::Role;
use serde_json::json;

const ANIMATIONS: &str = "enable-animations";
const REDUCED: &str = "reduced-motion";
const NOTE: &str = "state/mars/apps-before-reduce-motion.json";
const BUSY_DISK_WAIT: Duration = Duration::from_mins(1);
const DCONF: &str = r#"value="$(dirname "$0")/dconf-values/$(basename "$2")"
[ ! -e "$(dirname "$0")/refuses" ] || { echo "no bus" >&2; exit 1; }
[ ! -e "$(dirname "$0")/hangs" ] || exec sleep 60
later="$(dirname "$0")/later"
case "$1" in
read) [ ! -e "$value" ] || cat "$value"; exit;;
write) change="echo \"$3\" > $value";;
reset) change="rm -f $value";;
esac
[ ! -e "$(dirname "$0")/refuses-$(basename "$2")" ] || { echo "no bus" >&2; exit 1; }
if [ -e "$(dirname "$0")/sleeps" ]; then
    echo "$change" >> "$later"; echo "no bus" >&2; exit 1
fi
[ ! -e "$later" ] || { . "$later"; rm "$later"; }
eval "$change""#;

struct Person {
    folder: PathBuf,
    hyprland: Hyprland,
}

impl Person {
    fn new(name: &str) -> Person {
        let folder = format!("mars-core-accessibility-apps-{}-{name}", process::id());
        let home = env::temp_dir().join(folder);
        common::remove_dir_if_present(&home);
        fs::create_dir_all(home.join("bin/dconf-values")).unwrap();
        fs::create_dir_all(home.join("config/mars")).unwrap();
        fs::create_dir_all(home.join("state/mars")).unwrap();
        logging_script(&home.join("bin"), "dconf", DCONF);
        let hyprland = Hyprland::answering_ok(&home.join("run"));
        Person {
            folder: home,
            hyprland,
        }
    }

    fn has(&self, key: &str, value: &str) {
        fs::write(self.value_path(key), format!("{value}\n")).unwrap();
    }

    fn value(&self, key: &str) -> Option<String> {
        let value = fs::read_to_string(self.value_path(key)).ok()?;
        Some(value.trim().to_string())
    }

    fn values(&self) -> [Option<String>; 2] {
        [self.value(ANIMATIONS), self.value(REDUCED)]
    }

    fn value_path(&self, key: &str) -> PathBuf {
        self.folder.join("bin/dconf-values").join(key)
    }

    fn saved_as(&self, settings: &str) {
        fs::write(self.folder.join("config/mars/settings.toml"), settings).unwrap();
    }

    fn asked_of_dconf(&self) -> Vec<String> {
        calls(&self.folder.join("bin"))
    }

    fn changes_asked(&self) -> usize {
        self.asked_of_dconf()
            .iter()
            .filter(|call| !call.starts_with("dconf read"))
            .count()
    }

    fn note(&self) -> PathBuf {
        self.folder.join(NOTE)
    }

    fn note_says(&self, told: bool) -> bool {
        fs::read_to_string(self.note()).is_ok_and(|note| note.contains(&format!("\"told\":{told}")))
    }

    fn on(&self, core: &Core) {
        set(core, true);
        common::eventually(BUSY_DISK_WAIT, || self.note_says(true));
        assert_eq!(self.values(), told());
    }

    fn off(&self, core: &Core) {
        set(core, false);
        common::eventually(BUSY_DISK_WAIT, || !self.note().exists());
    }

    fn core(&self, more: &[&str]) -> Core {
        let path = format!("{}:/usr/bin:/bin", self.folder.join("bin").display());
        Core::start_with(
            &[&["--modules", "accessibility"], more].concat(),
            &[
                &[
                    ("PATH", path.as_str()),
                    (
                        "XDG_CONFIG_HOME",
                        self.folder.join("config").to_str().unwrap(),
                    ),
                    (
                        "XDG_STATE_HOME",
                        self.folder.join("state").to_str().unwrap(),
                    ),
                ][..],
                &self.hyprland.env(),
            ]
            .concat(),
        )
    }
}

impl Drop for Person {
    fn drop(&mut self) {
        common::remove_dir_if_present(&self.folder);
    }
}

fn set(core: &Core, reduce_motion: bool) {
    let answer = core
        .client(Role::Ctl)
        .call("accessibility.set", json!({"reduce_motion": reduce_motion}))
        .unwrap();
    done_or_unheard(answer);
}

fn text(value: &str) -> String {
    value.to_string()
}

fn started(core: &Core) {
    assert!(snap(&core.socket(), "accessibility").is_object());
}

fn refused(core: &Core) {
    common::eventually(BUSY_DISK_WAIT, || core.log().contains("no bus"));
}

fn told() -> [Option<String>; 2] {
    [Some(text("false")), Some(text("'reduce'"))]
}

#[test]
fn nothing_is_read_nor_written_until_it_is_turned_on() {
    let person = Person::new("never");
    let mut core = person.core(&[]);
    set(&core, false);
    core.restart();
    started(&core);
    assert!(!person.note().exists());
    person.on(&core);
    let animations = "/org/gnome/desktop/interface/enable-animations";
    let reduced = "/org/gnome/desktop/a11y/interface/reduced-motion";
    assert_eq!(
        person.asked_of_dconf(),
        [
            format!("dconf read {animations}"),
            format!("dconf read {reduced}"),
            format!("dconf write {animations} false"),
            format!("dconf write {reduced} 'reduce'"),
        ]
    );
}

#[test]
fn off_puts_back_what_was_set_and_what_was_never_set() {
    let person = Person::new("back");
    person.has(ANIMATIONS, "true");
    let core = person.core(&[]);
    person.on(&core);
    person.off(&core);
    assert_eq!(person.values(), [Some(text("true")), None]);
}

#[test]
fn animations_someone_had_off_themselves_stay_off() {
    let person = Person::new("own-off");
    person.has(ANIMATIONS, "false");
    let core = person.core(&[]);
    person.on(&core);
    person.off(&core);
    assert_eq!(person.values(), [Some(text("false")), None]);
    let animations = person
        .asked_of_dconf()
        .iter()
        .filter(|call| !call.starts_with("dconf read") && call.contains(ANIMATIONS))
        .count();
    assert_eq!(animations, 0, "{:?}", person.asked_of_dconf());
}

#[test]
fn what_someone_changes_while_it_is_on_is_theirs() {
    let person = Person::new("meanwhile");
    let mut core = person.core(&[]);
    person.on(&core);
    person.has(ANIMATIONS, "true");
    core.restart();
    started(&core);
    set(&core, true);
    person.off(&core);
    assert_eq!(person.values(), [Some(text("true")), None]);
}

#[test]
fn a_restart_while_it_is_on_changes_nothing_and_off_still_puts_theirs_back() {
    let person = Person::new("restart");
    person.has(ANIMATIONS, "true");
    person.has(REDUCED, "'no-preference'");
    let mut core = person.core(&[]);
    person.on(&core);
    let changes = person.changes_asked();
    core.restart();
    started(&core);
    set(&core, true);
    person.off(&core);
    assert_eq!(person.changes_asked(), changes + 2);
    assert_eq!(
        person.values(),
        [Some(text("true")), Some(text("'no-preference'"))]
    );
}

#[test]
fn a_core_that_ended_before_the_apps_were_told_finishes_at_its_next_start() {
    let person = Person::new("cut-short-on");
    person.has(ANIMATIONS, "true");
    fs::write(person.folder.join("bin/refuses"), "").unwrap();
    let mut core = person.core(&[]);
    set(&core, true);
    refused(&core);
    assert_eq!(person.values(), [Some(text("true")), None]);
    fs::remove_file(person.folder.join("bin/refuses")).unwrap();
    core.restart();
    common::eventually(BUSY_DISK_WAIT, || person.note_says(true));
    assert_eq!(person.values(), told());
    person.off(&core);
    assert_eq!(person.values(), [Some(text("true")), None]);
}

#[test]
fn a_dconf_that_never_answers_holds_up_no_set_and_is_asked_again_at_the_next_start() {
    let person = Person::new("hangs");
    person.has(ANIMATIONS, "true");
    fs::write(person.folder.join("bin/hangs"), "").unwrap();
    let mut core = person.core(&[]);
    set(&core, true);
    common::eventually(BUSY_DISK_WAIT, || person.asked_of_dconf().len() == 1);
    for reduce_motion in [false, true] {
        set(&core, reduce_motion);
        assert_eq!(
            snap(&core.socket(), "accessibility"),
            json!({"reduce_motion": reduce_motion})
        );
    }
    assert_eq!(person.asked_of_dconf().len(), 1);
    assert_eq!(person.values(), [Some(text("true")), None]);
    fs::remove_file(person.folder.join("bin/hangs")).unwrap();
    core.restart();
    common::eventually(BUSY_DISK_WAIT, || person.note_says(true));
    assert_eq!(person.values(), told());
    person.off(&core);
    assert_eq!(person.values(), [Some(text("true")), None]);
}

#[test]
fn a_core_that_ended_halfway_through_telling_them_keeps_what_was_theirs() {
    let person = Person::new("halfway-on");
    person.saved_as("[accessibility]\nreduce_motion = true\n");
    person.has(ANIMATIONS, "false");
    let theirs = json!({
        "theirs": {
            "/org/gnome/desktop/interface/enable-animations": "true",
            "/org/gnome/desktop/a11y/interface/reduced-motion": null,
        },
        "told": false,
    });
    fs::write(person.note(), theirs.to_string()).unwrap();
    let core = person.core(&[]);
    common::eventually(BUSY_DISK_WAIT, || person.note_says(true));
    assert_eq!(person.values(), told());
    person.off(&core);
    assert_eq!(person.values(), [Some(text("true")), None]);
}

#[test]
fn a_core_that_ended_before_putting_theirs_back_does_it_at_its_next_start() {
    let person = Person::new("cut-short-off");
    person.has(ANIMATIONS, "true");
    let mut core = person.core(&[]);
    person.on(&core);
    fs::write(person.folder.join("bin/refuses"), "").unwrap();
    set(&core, false);
    refused(&core);
    assert_eq!(person.values(), told());
    assert!(person.note_says(false));
    fs::remove_file(person.folder.join("bin/refuses")).unwrap();
    core.restart();
    common::eventually(BUSY_DISK_WAIT, || !person.note().exists());
    assert_eq!(person.values(), [Some(text("true")), None]);
}

#[test]
fn on_again_after_an_off_that_stopped_halfway_tells_the_apps_again() {
    let person = Person::new("halfway-off");
    person.has(ANIMATIONS, "true");
    let core = person.core(&[]);
    person.on(&core);
    let refuses = person.folder.join("bin").join(format!("refuses-{REDUCED}"));
    fs::write(&refuses, "").unwrap();
    set(&core, false);
    refused(&core);
    assert_eq!(
        person.values(),
        [Some(text("true")), Some(text("'reduce'"))]
    );
    fs::remove_file(&refuses).unwrap();
    person.on(&core);
    person.off(&core);
    assert_eq!(person.values(), [Some(text("true")), None]);
}

#[test]
fn what_someone_changed_before_an_off_that_stopped_halfway_is_still_theirs() {
    let person = Person::new("halfway-theirs");
    let core = person.core(&[]);
    person.on(&core);
    person.has(ANIMATIONS, "true");
    let refuses = person.folder.join("bin").join(format!("refuses-{REDUCED}"));
    fs::write(&refuses, "").unwrap();
    set(&core, false);
    refused(&core);
    fs::remove_file(&refuses).unwrap();
    person.on(&core);
    person.off(&core);
    assert_eq!(person.values(), [Some(text("true")), None]);
}

#[test]
fn a_change_dconf_gave_up_on_and_made_later_does_not_win_over_the_last_choice() {
    let person = Person::new("made-later");
    person.has(ANIMATIONS, "true");
    let core = person.core(&[]);
    fs::write(person.folder.join("bin/sleeps"), "").unwrap();
    set(&core, true);
    refused(&core);
    assert_eq!(person.values(), [Some(text("true")), None]);
    fs::remove_file(person.folder.join("bin/sleeps")).unwrap();
    person.off(&core);
    assert!(!person.folder.join("bin/later").exists());
    assert_eq!(person.values(), [Some(text("true")), None]);
}

#[test]
fn a_start_with_a_file_that_cannot_be_read_leaves_the_apps_as_they_are() {
    let person = Person::new("broken-file");
    let mut core = person.core(&[]);
    person.on(&core);
    let changes = person.changes_asked();
    assert_eq!(person.hyprland.heard(1).len(), 1);
    person.saved_as("[accessibility]\nreduce_motion = true\n[windows\n");
    core.restart();
    started(&core);
    let failed = core
        .client(Role::Ctl)
        .call("accessibility.set", json!({"reduce_motion": false}))
        .unwrap()
        .unwrap_err();
    assert_eq!(failed.code, "failed");
    assert_eq!(person.hyprland.asked().len(), 1);
    person.saved_as("[accessibility]\nreduce_motion = true\n");
    set(&core, true);
    person.off(&core);
    assert_eq!(person.changes_asked(), changes + 2);
}

#[test]
fn a_core_that_only_watches_tells_no_app() {
    let person = Person::new("watching");
    person.saved_as("[accessibility]\nreduce_motion = true\n");
    let core = person.core(&["--observe"]);
    let refused = core
        .client(Role::Ctl)
        .call("accessibility.set", json!({"reduce_motion": false}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "denied");
    assert_eq!(
        snap(&core.socket(), "accessibility"),
        json!({"reduce_motion": true})
    );
    assert_eq!(person.hyprland.asked(), Vec::<String>::new());
    assert_eq!(person.asked_of_dconf(), Vec::<String>::new());
}
