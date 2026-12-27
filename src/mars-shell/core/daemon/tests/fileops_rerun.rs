#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

use common::files::{Tree, Watcher};
use common::{LONG_WAIT, snap};
use mars_core_proto::Role;
use serde_json::{Value, json};

const JOBS: &str = "fileops.jobs";

fn row<'rows>(rows: &'rows Value, job: &str) -> Option<&'rows Value> {
    rows.as_array()?.iter().find(|row| row["id"] == job)
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn locked(path: &Path, locked: bool) {
    let mode = if locked { 0o000 } else { 0o644 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn started(watcher: &mut Watcher, verb: &str, args: Value) -> String {
    let started = watcher.client.call(verb, args).unwrap().unwrap();
    started["job"].as_str().unwrap().to_string()
}

fn ended(watcher: &mut Watcher, job: &str, troubled: bool) -> Value {
    ended_after(watcher, job, troubled, &Value::Null)
}

fn ended_after(watcher: &mut Watcher, job: &str, troubled: bool, before: &Value) -> Value {
    let rows = watcher.until(JOBS, LONG_WAIT, |rows| {
        row(rows, job).is_some_and(|row| {
            let has_problems = row["problems"]
                .as_array()
                .is_some_and(|all| !all.is_empty());
            row["phase"] == "done" && has_problems == troubled && row["ended"] != *before
        })
    });
    row(&rows, job).unwrap().clone()
}

fn retried(watcher: &mut Watcher, job: &str, before: &Value, troubled: bool) -> Value {
    watcher
        .client
        .call("fileops.retry", json!({"job": job}))
        .unwrap()
        .unwrap();
    ended_after(watcher, job, troubled, &before["ended"])
}

fn has_read_its_journals(core: &common::Core) {
    assert!(snap(&core.socket(), JOBS).is_array());
}

fn rig(name: &str) -> (Tree, common::Core) {
    let tree = Tree::new(name);
    let core = tree.core_with_modules("fileops", &[], &[]);
    has_read_its_journals(&core);
    (tree, core)
}

#[test]
fn retrying_a_duplicate_makes_no_second_copy_of_what_landed() {
    let (tree, core) = rig("fileops-rerun-duplicate");
    let folder = tree.folder("Box");
    for name in ["a.txt", "b.txt", "c.txt"] {
        fs::write(folder.join(name), name).unwrap();
    }
    fs::create_dir(folder.join("Album")).unwrap();
    fs::write(folder.join("Album/one.jpg"), "1").unwrap();
    fs::write(folder.join("Album/two.jpg"), "2").unwrap();
    locked(&folder.join("c.txt"), true);
    locked(&folder.join("Album/two.jpg"), true);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);
    let sources = ["a.txt", "b.txt", "c.txt", "Album"].map(|name| folder.join(name));
    let job = started(
        &mut watcher,
        "fileops.duplicate",
        json!({"sources": sources, "window": "w1"}),
    );
    let first = ended(&mut watcher, &job, true);

    let second = retried(&mut watcher, &job, &first, true);
    locked(&folder.join("c.txt"), false);
    locked(&folder.join("Album/two.jpg"), false);
    retried(&mut watcher, &job, &second, false);

    assert_eq!(
        names_in(&folder),
        [
            "Album", "Album 2", "a 2.txt", "a.txt", "b 2.txt", "b.txt", "c 2.txt", "c.txt"
        ]
    );
    assert_eq!(names_in(&folder.join("Album 2")), ["one.jpg", "two.jpg"]);
}

#[test]
fn retrying_a_paste_into_its_own_folder_makes_no_second_copy() {
    let (tree, core) = rig("fileops-rerun-beside");
    let folder = tree.folder("Box");
    fs::write(folder.join("a.txt"), "a").unwrap();
    fs::create_dir(folder.join("Album")).unwrap();
    fs::write(folder.join("Album/one.jpg"), "1").unwrap();
    fs::write(folder.join("Album/two.jpg"), "2").unwrap();
    locked(&folder.join("Album/two.jpg"), true);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);
    let sources = [folder.join("a.txt"), folder.join("Album")];
    let job = started(
        &mut watcher,
        "fileops.copy",
        json!({"sources": sources, "into": folder, "window": "w1"}),
    );
    let first = ended(&mut watcher, &job, true);

    locked(&folder.join("Album/two.jpg"), false);
    retried(&mut watcher, &job, &first, false);

    assert_eq!(names_in(&folder), ["Album", "Album 2", "a 2.txt", "a.txt"]);
    assert_eq!(names_in(&folder.join("Album 2")), ["one.jpg", "two.jpg"]);
}

fn journaled(core: &common::Core, file: &str, first: &Value, finished: &[&Path]) {
    let journals = core.dir.join("state/mars/fileops");
    fs::create_dir_all(&journals).unwrap();
    let lines: Vec<String> = std::iter::once(first.clone())
        .chain(finished.iter().map(|source| json!({ "finished": source })))
        .map(|line| line.to_string())
        .collect();
    let text = format!("{}\n", lines.join("\n"));
    fs::write(journals.join(file), text).unwrap();
}

fn continued(watcher: &mut Watcher, job: &str) {
    watcher.until(JOBS, LONG_WAIT, |rows| {
        row(rows, job).is_some_and(|row| row["phase"] == "interrupted")
    });
    let answer = watcher
        .client
        .call("fileops.continue", json!({"job": job}))
        .unwrap();
    if answer.is_ok() {
        watcher.until(JOBS, LONG_WAIT, |rows| {
            row(rows, job).is_some_and(|row| row["phase"] == "done")
        });
    }
}

#[test]
fn continuing_a_cut_off_duplicate_reruns_only_what_wasnt_finished() {
    let (tree, mut core) = rig("fileops-rerun-continue");
    let folder = tree.folder("Box");
    fs::write(folder.join("a.txt"), "a").unwrap();
    fs::write(folder.join("b.txt"), "b").unwrap();
    fs::write(folder.join("a 2.txt"), "a").unwrap();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let first = json!({"kind": "duplicate", "sources": [a, b], "window": "w1", "started": 1.0});
    journaled(&core, "9.duplicate.jsonl", &first, &[&a]);
    core.restart();
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);

    continued(&mut watcher, "9");

    assert_eq!(names_in(&folder), ["a 2.txt", "a.txt", "b 2.txt", "b.txt"]);
}

fn archive_of(tree: &Tree, names: &[&str], climbing: bool) -> PathBuf {
    let made = tree.folder("made");
    for name in names {
        fs::write(made.join(name), *name).unwrap();
    }
    let mut packed_names = names.join(" ");
    if climbing {
        symlink(tree.folder("Elsewhere"), made.join("link")).unwrap();
        fs::write(made.join("pwn.txt"), "pwn").unwrap();
        packed_names.push_str(" link pwn.txt");
    }
    let archive = tree.folder("Downloads").join("pack.tar");
    let script = format!(
        "bsdtar -cf '{}' -P -s '|^pwn.txt$|link/pwn.txt|' {packed_names}",
        archive.display()
    );
    let packed = Command::new("sh")
        .args(["-c", &script])
        .current_dir(&made)
        .status()
        .unwrap();
    assert!(packed.success());
    archive
}

#[test]
fn retrying_an_extract_that_landed_in_its_own_folder_makes_no_second_folder() {
    let (tree, core) = rig("fileops-rerun-extract");
    let archive = archive_of(&tree, &["a.txt", "b.txt"], true);
    let into = tree.folder("Out");
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);
    let job = started(
        &mut watcher,
        "fileops.extract",
        json!({"sources": [archive], "into": into, "window": "w1"}),
    );
    let first = ended(&mut watcher, &job, true);
    assert_eq!(names_in(&into), ["pack"]);

    let answer = watcher
        .client
        .call("fileops.retry", json!({"job": job}))
        .unwrap();
    if answer.is_ok() {
        ended_after(&mut watcher, &job, true, &first["ended"]);
    }

    assert_eq!(names_in(&into), ["pack"]);
    assert_eq!(names_in(&into.join("pack")), ["a.txt", "b.txt", "link"]);
    assert_eq!(names_in(&tree.home.join("Elsewhere")), Vec::<String>::new());
}

#[test]
fn continuing_a_cut_off_extract_that_had_landed_makes_no_second_folder() {
    let (tree, mut core) = rig("fileops-rerun-extract-continue");
    let archive = archive_of(&tree, &["a.txt", "b.txt"], false);
    let into = tree.folder("Out");
    fs::create_dir(into.join("pack")).unwrap();
    fs::write(into.join("pack/a.txt"), "a.txt").unwrap();
    fs::write(into.join("pack/b.txt"), "b.txt").unwrap();
    let first = json!({"kind": "extract", "sources": [archive], "into": into, "window": "w1", "started": 1.0});
    journaled(&core, "4.extract.jsonl", &first, &[&archive]);
    core.restart();
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);

    continued(&mut watcher, "4");

    assert_eq!(names_in(&into), ["pack"]);
}

fn moment(seconds: i64, nanos: i64) -> Value {
    json!([seconds, nanos])
}

fn print_of(path: &Path) -> Value {
    use std::os::unix::fs::MetadataExt as _;
    let found = fs::symlink_metadata(path).unwrap();
    let born = found
        .created()
        .ok()
        .and_then(|born| born.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| json!([since.as_secs(), since.subsec_nanos()]));
    json!({
        "device": found.dev(),
        "inode": found.ino(),
        "born": born,
        "size": found.size(),
        "modified": moment(found.mtime(), found.mtime_nsec()),
        "changed": moment(found.ctime(), found.ctime_nsec()),
        "folder": found.is_dir(),
    })
}

#[test]
fn continuing_a_cut_off_delete_removes_only_the_items_it_was_told_to() {
    let (tree, mut core) = rig("fileops-rerun-delete-prints");
    let folder = tree.folder("Box");
    let (same, replaced, unprinted) = (
        folder.join("same.txt"),
        folder.join("replaced.txt"),
        folder.join("unprinted.txt"),
    );
    for path in [&same, &replaced, &unprinted] {
        fs::write(path, "chosen").unwrap();
    }
    let prints = json!([
        {"source": same, "print": print_of(&same)},
        {"source": replaced, "print": print_of(&replaced)},
    ]);
    let first = json!({
        "kind": "delete",
        "sources": [same, replaced, unprinted],
        "window": "w1",
        "started": 1.0,
        "prints": prints,
    });
    journaled(&core, "8.delete.jsonl", &first, &[]);
    fs::write(folder.join("replaced.txt.saving"), "saved since").unwrap();
    fs::rename(folder.join("replaced.txt.saving"), &replaced).unwrap();
    core.restart();
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);

    continued(&mut watcher, "8");

    let rows = watcher.until(JOBS, LONG_WAIT, |rows| {
        row(rows, "8").is_some_and(|row| row["phase"] == "done")
    });
    let mut codes: Vec<(String, String)> = row(&rows, "8").unwrap()["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| {
            (
                problem["code"].as_str().unwrap().to_string(),
                problem["path"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    codes.sort();
    assert_eq!(
        codes,
        [
            (
                "changed".to_string(),
                replaced.to_string_lossy().into_owned()
            ),
            (
                "changed".to_string(),
                unprinted.to_string_lossy().into_owned()
            ),
        ]
    );
    assert!(same.symlink_metadata().is_err());
    assert_eq!(fs::read_to_string(&replaced).unwrap(), "saved since");
    assert_eq!(fs::read_to_string(&unprinted).unwrap(), "chosen");
}

#[test]
fn continuing_a_cut_off_trash_leaves_an_item_saved_under_its_name_since() {
    let (tree, mut core) = rig("fileops-rerun-trash-prints");
    let folder = tree.folder("Box");
    let replaced = folder.join("replaced.txt");
    fs::write(&replaced, "chosen").unwrap();
    let first = json!({
        "kind": "trash",
        "sources": [replaced],
        "window": "w1",
        "started": 1.0,
        "prints": [{"source": replaced, "print": print_of(&replaced)}],
    });
    journaled(&core, "7.trash.jsonl", &first, &[]);
    fs::write(folder.join("replaced.txt.saving"), "saved since").unwrap();
    fs::rename(folder.join("replaced.txt.saving"), &replaced).unwrap();
    core.restart();
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);

    continued(&mut watcher, "7");

    let rows = watcher.until(JOBS, LONG_WAIT, |rows| {
        row(rows, "7").is_some_and(|row| row["phase"] == "done")
    });
    assert_eq!(row(&rows, "7").unwrap()["problems"][0]["code"], "changed");
    assert_eq!(fs::read_to_string(&replaced).unwrap(), "saved since");
    assert!(
        !tree
            .home
            .join(".local/share/Trash/files/replaced.txt")
            .exists()
    );
}

#[test]
fn a_delete_journal_written_before_prints_loads_and_deletes_nothing() {
    let (tree, mut core) = rig("fileops-rerun-delete-old-journal");
    let kept = tree.folder("Box").join("kept.txt");
    fs::write(&kept, "chosen").unwrap();
    let first = json!({"kind": "delete", "sources": [kept], "window": "w1", "started": 1.0});
    journaled(&core, "6.delete.jsonl", &first, &[]);
    core.restart();
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);

    continued(&mut watcher, "6");

    let rows = watcher.until(JOBS, LONG_WAIT, |rows| {
        row(rows, "6").is_some_and(|row| row["phase"] == "done")
    });
    assert_eq!(row(&rows, "6").unwrap()["problems"][0]["code"], "changed");
    assert_eq!(fs::read_to_string(&kept).unwrap(), "chosen");
}
