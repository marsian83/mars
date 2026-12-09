use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use serde_json::{Value, json};

use super::blocked::{Blocked, blocked};
use super::changes_summary::{Change, Naming, changes_summary};
use super::history_file::HistoryFile;
use super::places::Places;
use super::published::published;
use super::undo::point_number;

const POLICY: &str = r#"<policyconfig><action id="com.marslinux.undo.undo-to"/></policyconfig>"#;
const BOOT_COUNT_PATH: &str = "LoaderBootCountPath-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";
const HISTORY: &str = r#"{
  "updated": 1796216580,
  "points": [
    {"n": 12, "when": 1795593600, "kind": "update",
     "changes": ["linux\t6.12.1-1", "firefox\t133.0-1", "mesa\t24.3.0-1"], "kernel": "6.12.1-arch1-1"},
    {"n": 15, "when": 1795942800, "kind": "install",
     "changes": ["steam\t-"], "kernel": "6.12.4-arch1-1"},
    {"n": 14, "when": 1795856400, "kind": "undid",
     "changes": [], "kernel": "6.12.4-arch1-1"},
    {"n": 13, "when": 1795785600, "kind": "remove",
     "changes": ["-gimp"], "kernel": "6.12.4-arch1-1"}
  ],
  "undoing": {"n": 13, "before": 16}
}"#;

struct Machine {
    root: PathBuf,
}

impl Machine {
    fn new(case: &str) -> Machine {
        let root = env::temp_dir().join(format!("mars-core-history-{}-{case}", process::id()));
        fs::remove_dir_all(&root).ok();
        let machine = Machine { root };
        machine.write(
            "usr/share/polkit-1/actions/com.marslinux.undo.policy",
            POLICY,
        );
        fs::create_dir_all(machine.root.join("var/lib/mars-boot")).expect("a scratch folder");
        fs::create_dir_all(machine.root.join("var/lib/pacman")).expect("a scratch folder");
        machine
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("a file in a folder")).expect("a scratch folder");
        fs::write(path, text).expect("a scratch file");
    }

    fn boot_entry(&self, entry: &str) {
        let mut variable = vec![6, 0, 0, 0];
        let loader_path = format!("\\loader\\entries\\{entry}\0");
        for unit in loader_path.encode_utf16() {
            variable.extend(unit.to_le_bytes());
        }
        let path = self
            .root
            .join("sys/firmware/efi/efivars")
            .join(BOOT_COUNT_PATH);
        fs::create_dir_all(path.parent().expect("a file in a folder")).expect("a scratch folder");
        fs::write(path, variable).expect("a scratch file");
    }

    fn places(&self) -> Places {
        Places::under(self.root.clone())
    }

    fn blocked(&self) -> Option<Blocked> {
        blocked(&self.places(), None)
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn app_named(package: &str) -> Option<String> {
    match package {
        "firefox" => Some("Firefox".to_string()),
        "steam" => Some("Steam".to_string()),
        _ => None,
    }
}

fn kernels() -> Vec<String> {
    vec!["linux".to_string()]
}

fn summary_of(entries: &[&str]) -> String {
    let entries: Vec<String> = entries.iter().map(ToString::to_string).collect();
    let kernels = kernels();
    let naming = Naming {
        kernels: &kernels,
        app_name: &app_named,
    };
    changes_summary(&entries, &naming)
}

fn topic(history: &str, running_kernel: Option<&str>) -> Value {
    let history = HistoryFile::parse(history).expect("a history");
    let kernels = kernels();
    let naming = Naming {
        kernels: &kernels,
        app_name: &app_named,
    };
    published(&history, None, running_kernel, &naming)
}

#[test]
fn changes_are_upgrades_installs_and_removals() {
    assert_eq!(
        Change::parse("firefox\t133.0-1"),
        Some(Change::Brought("firefox"))
    );
    assert_eq!(Change::parse("steam\t-"), Some(Change::Brought("steam")));
    assert_eq!(Change::parse("-gimp"), Some(Change::Removed("gimp")));
    assert_eq!(Change::parse("-"), None);
    assert_eq!(Change::parse("firefox"), None);
    assert_eq!(Change::parse("\t1.0"), None);
}

#[test]
fn the_summary_names_a_new_kernel_and_apps_first() {
    assert_eq!(
        summary_of(&[
            "mesa\t24.3.0-1",
            "linux\t6.12.1-1",
            "firefox\t133.0-1",
            "glibc\t2.40-1"
        ]),
        "4 changes, including a new kernel and Firefox"
    );
    assert_eq!(summary_of(&["steam\t-"]), "1 change: Steam");
    assert_eq!(
        summary_of(&["linux\t6.12.1-1", "firefox\t133.0-1"]),
        "2 changes: a new kernel and Firefox"
    );
}

#[test]
fn without_apps_the_summary_names_packages() {
    assert_eq!(
        summary_of(&["mesa\t24.3.0-1", "glibc\t2.40-1", "-gimp"]),
        "3 changes, including mesa and glibc"
    );
    assert_eq!(summary_of(&["-linux"]), "1 change: linux");
    assert_eq!(summary_of(&[]), "");
}

#[test]
fn points_are_newest_first_with_what_undoing_them_undoes() {
    let topic = topic(HISTORY, Some("6.12.4-arch1-1"));
    let numbers: Vec<u64> = topic["points"]
        .as_array()
        .expect("points")
        .iter()
        .map(|point| point["n"].as_u64().expect("a number"))
        .collect();
    assert_eq!(numbers, [15, 14, 13, 12]);
    assert_eq!(topic["points"][0]["undoes"], 1);
    assert_eq!(topic["points"][0]["kind"], "install");
    assert_eq!(topic["points"][0]["changes_summary"], "Steam");
    assert_eq!(topic["points"][1]["kind"], "undid");
    assert_eq!(topic["points"][1]["redoes"], 1);
    assert_eq!(topic["points"][1]["undoes"], Value::Null);
    assert_eq!(topic["points"][2]["undoes"], 2);
    assert_eq!(topic["points"][3]["undoes"], 3);
    assert_eq!(topic["updated"], 1_796_216_580);
    assert_eq!(topic["undoing"], json!({"n": 13, "before": 16}));
    assert_eq!(topic["blocked"], Value::Null);
}

fn point(n: u64, kind: &str) -> Value {
    json!({"n": n, "when": 1_795_000_000 + n * 1000, "kind": kind, "changes": []})
}

fn undid(n: u64, to: u64) -> Value {
    json!({"n": n, "when": 1_795_000_000 + n * 1000, "kind": "undid", "changes": [], "to": to})
}

fn rows_of(points: &[Value]) -> Vec<(u64, Value)> {
    let history = json!({"points": points}).to_string();
    topic(&history, None)["points"]
        .as_array()
        .expect("points")
        .iter()
        .map(|row| {
            let count = match row["kind"].as_str() {
                Some("undid") => json!({"redoes": row["redoes"]}),
                _ => json!({"undoes": row["undoes"]}),
            };
            (row["n"].as_u64().expect("a number"), count)
        })
        .collect()
}

#[test]
fn an_undo_hides_what_it_reverted_and_redoes_it() {
    let rows = rows_of(&[
        point(10, "update"),
        point(11, "update"),
        point(12, "update"),
        undid(13, 11),
        point(14, "install"),
        point(15, "update"),
    ]);
    assert_eq!(
        rows,
        [
            (15, json!({"undoes": 1})),
            (14, json!({"undoes": 2})),
            (13, json!({"redoes": 2})),
            (10, json!({"undoes": 3})),
        ]
    );
}

#[test]
fn a_later_undo_redoes_only_what_was_live_when_it_ran() {
    let rows = rows_of(&[
        point(10, "update"),
        point(11, "update"),
        undid(12, 11),
        point(13, "remove"),
        undid(14, 10),
    ]);
    assert_eq!(rows, [(14, json!({"redoes": 2}))]);
}

#[test]
fn a_redo_brings_back_what_the_undo_it_reverted_had_hidden() {
    let rows = rows_of(&[
        point(10, "update"),
        point(11, "update"),
        undid(12, 10),
        undid(13, 12),
    ]);
    assert_eq!(
        rows,
        [
            (13, json!({"redoes": 0})),
            (11, json!({"undoes": 1})),
            (10, json!({"undoes": 2})),
        ]
    );
}

#[test]
fn an_undo_without_its_point_redoes_one_and_hides_nothing() {
    let rows = rows_of(&[
        point(10, "update"),
        json!({"n": 11, "when": 1_795_011_000, "kind": "undid"}),
    ]);
    assert_eq!(
        rows,
        [(11, json!({"redoes": 1})), (10, json!({"undoes": 1}))]
    );
}

#[test]
fn a_bad_point_is_skipped_and_the_rest_are_kept() {
    let history = HistoryFile::parse(
        r#"{"written_by": "a newer mars-undo", "updated": 1796216580, "points": [
            {"n": 10, "when": 1795000000, "kind": "update"},
            {"n": 11, "when": 1795001000, "kind": "rebase"},
            {"n": -12, "when": 1795002000, "kind": "update"},
            {"n": 13, "when": 1795003000.5, "kind": "update"},
            {"n": 14, "when": 1795004000, "kind": "install", "changes": ["steam\t-"]}
        ]}"#,
    )
    .expect("a history");
    let kept: Vec<u64> = history.points.iter().map(|point| point.n).collect();
    assert_eq!(kept, [10, 14]);
    assert_eq!(history.updated, Some(1_796_216_580));
}

#[test]
fn a_point_on_another_kernel_changes_the_kernel() {
    let topic = topic(HISTORY, Some("6.12.4-arch1-1"));
    assert_eq!(topic["points"][0]["kernel_changes"], false);
    assert_eq!(topic["points"][3]["kernel_changes"], true);
    let unknown = published(
        &HistoryFile::parse(HISTORY).expect("a history"),
        Some(Blocked::Busy),
        None,
        &Naming {
            kernels: &[],
            app_name: &app_named,
        },
    );
    assert_eq!(unknown["points"][3]["kernel_changes"], false);
    assert_eq!(unknown["blocked"], "busy");
}

#[test]
fn a_missing_or_broken_history_has_no_points() {
    let machine = Machine::new("missing");
    assert!(
        HistoryFile::read(&machine.places().boot_state())
            .points
            .is_empty()
    );
    machine.write(
        "var/lib/mars-boot/history.json",
        "{\"points\": [{\"n\": \"x\"}]}",
    );
    assert!(
        HistoryFile::read(&machine.places().boot_state())
            .points
            .is_empty()
    );
    machine.write("var/lib/mars-boot/history.json", HISTORY);
    assert_eq!(
        HistoryFile::read(&machine.places().boot_state())
            .points
            .len(),
        4
    );
}

#[test]
fn nothing_blocks_a_proven_idle_system() {
    let machine = Machine::new("idle");
    machine.boot_entry("mars+0-3.conf");
    machine.write("run/mars-undo/good", "");
    assert_eq!(machine.blocked(), None);
}

#[test]
fn a_system_without_undo_to_is_older() {
    let machine = Machine::new("old");
    machine.write(
        "usr/share/polkit-1/actions/com.marslinux.undo.policy",
        "<policyconfig/>",
    );
    assert_eq!(machine.blocked(), Some(Blocked::OldSystem));
    fs::remove_file(
        machine
            .root
            .join("usr/share/polkit-1/actions/com.marslinux.undo.policy"),
    )
    .expect("the policy was written");
    assert_eq!(machine.blocked(), Some(Blocked::OldSystem));
}

#[test]
fn trouble_and_an_undo_in_progress_block() {
    let machine = Machine::new("trouble");
    for pending in ["undone", "undone.new", "undo-missing"] {
        let path = format!("var/lib/mars-boot/{pending}");
        machine.write(&path, "12\tuuid\n");
        assert_eq!(machine.blocked(), Some(Blocked::UndoPending), "{pending}");
        fs::remove_file(machine.root.join(path)).expect("it was written");
    }
    machine.write(
        "run/mars-undo/trouble",
        "failed\t12\t-\tsystem\tx.service\n",
    );
    assert_eq!(machine.blocked(), Some(Blocked::Trouble));
}

#[test]
fn a_boot_being_tried_is_counted_until_its_check_passes() {
    let machine = Machine::new("counted");
    machine.boot_entry("mars+2-1.conf");
    assert_eq!(machine.blocked(), Some(Blocked::Counted));
    machine.write("run/mars-undo/good", "");
    assert_eq!(machine.blocked(), None);
    machine.boot_entry("mars.conf");
    fs::remove_file(machine.root.join("run/mars-undo/good")).expect("it was written");
    assert_eq!(machine.blocked(), None);
}

#[test]
fn an_update_since_this_boot_is_counted() {
    let machine = Machine::new("updated");
    let places = machine.places();
    assert_eq!(blocked(&places, Some(1_577_836_800)), None);
    assert_eq!(
        blocked(&places, Some(32_472_144_000)),
        Some(Blocked::Counted)
    );
}

#[test]
fn pacman_running_is_busy() {
    let machine = Machine::new("busy");
    machine.write("var/lib/pacman/db.lck", "");
    assert_eq!(machine.blocked(), Some(Blocked::Busy));
}

#[test]
fn only_a_plain_point_number_is_taken() {
    assert_eq!(point_number(&json!({"n": 12})).expect("a number"), 12);
    for wrong in [
        json!({"n": "12"}),
        json!({"n": -1}),
        json!({"n": 0}),
        json!({"n": 1.5}),
        json!({}),
    ] {
        assert!(point_number(&wrong).is_err(), "{wrong}");
    }
}
