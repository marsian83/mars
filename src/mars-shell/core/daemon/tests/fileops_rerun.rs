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
fn retrying_an_extract_finishes_the_folder_it_kept_beside_a_file() {
    let (tree, core) = rig("fileops-rerun-extract-beside");
    let made = tree.folder("made/Disc");
    for name in ["one", "two", "pwn.txt"] {
        fs::write(made.join(name), name).unwrap();
    }
    symlink(tree.folder("Elsewhere"), made.join("link")).unwrap();
    let archive = tree.folder("Downloads").join("pack.tar");
    let packed = Command::new("bsdtar")
        .args(["-P", "-s", "|^Disc/pwn.txt$|Disc/link/pwn.txt|", "-cf"])
        .arg(&archive)
        .arg("-C")
        .arg(tree.home.join("made"))
        .args(["Disc/one", "Disc/two", "Disc/link", "Disc/pwn.txt"])
        .status()
        .unwrap();
    assert!(packed.success());
    let into = tree.folder("Out");
    fs::write(into.join("Disc"), "a file").unwrap();
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);
    let job = started(
        &mut watcher,
        "fileops.extract",
        json!({"sources": [archive], "into": into, "window": "w1", "on_clash": "keep_both"}),
    );
    let mut last = ended(&mut watcher, &job, true);
    assert_eq!(names_in(&into), ["Disc", "Disc 2"]);
    fs::remove_file(into.join("Disc 2/two")).unwrap();

    for _ in 0..2 {
        last = retried(&mut watcher, &job, &last, true);
        assert_eq!(names_in(&into), ["Disc", "Disc 2"]);
        assert_eq!(names_in(&into.join("Disc 2")), ["link", "one", "two"]);
    }
    assert_eq!(fs::read_to_string(into.join("Disc")).unwrap(), "a file");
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

const LONG_AGO: u64 = 1_500_000_000;

fn old_file(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    let file = fs::File::options().write(true).open(path).unwrap();
    let written = std::time::UNIX_EPOCH + std::time::Duration::from_secs(LONG_AGO);
    file.set_modified(written).unwrap();
}

fn texts_in(folder: &Path) -> Vec<(String, String)> {
    names_in(folder)
        .into_iter()
        .map(|name| {
            let text = fs::read_to_string(folder.join(&name)).unwrap();
            (name, text)
        })
        .collect()
}

fn texts(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(name, text)| ((*name).to_string(), (*text).to_string()))
        .collect()
}

fn in_the_trash(tree: &Tree) -> Vec<(String, String)> {
    let files = tree.home.join(".local/share/Trash/files");
    if files.exists() {
        texts_in(&files)
    } else {
        Vec::new()
    }
}

struct TwoAlbums {
    from: PathBuf,
    into: PathBuf,
    merged: PathBuf,
}

fn two_albums(tree: &Tree) -> TwoAlbums {
    let from = tree.folder("From").join("Album");
    let into = tree.folder("Into");
    let merged = into.join("Album");
    for folder in [&from, &merged] {
        fs::create_dir(folder).unwrap();
    }
    for name in ["1", "2", "3"] {
        fs::write(from.join(name), format!("new {name}")).unwrap();
        old_file(&merged.join(name), &format!("old one {name}"));
    }
    TwoAlbums { from, into, merged }
}

fn answered_replace(albums: &TwoAlbums) -> Value {
    let clashes: Vec<Value> = ["1", "2", "3"]
        .iter()
        .map(|name| {
            json!({
                "path": albums.merged.join(name),
                "size": format!("old one {name}").len(),
                "modified": LONG_AGO,
                "answer": "replace",
            })
        })
        .collect();
    json!({"about": albums.into, "clashes": clashes})
}

fn cut_off_copy(core: &common::Core, albums: &TwoAlbums, answered: &[Value]) {
    let first = json!({
        "kind": "copy",
        "sources": [albums.from],
        "into": albums.into,
        "window": "w1",
        "started": 1.0,
        "answered": answered,
    });
    journaled(core, "5.copy.jsonl", &first, &[]);
}

#[test]
fn continuing_after_replace_replaces_the_rest_and_leaves_what_had_landed() {
    let (tree, mut core) = rig("fileops-rerun-replace");
    core.stop();
    let albums = two_albums(&tree);
    fs::copy(albums.from.join("1"), albums.merged.join("1")).unwrap();
    cut_off_copy(&core, &albums, &[answered_replace(&albums)]);
    core.restart();
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);

    continued(&mut watcher, "5");

    assert_eq!(
        texts_in(&albums.merged),
        texts(&[("1", "new 1"), ("2", "new 2"), ("3", "new 3")])
    );
    assert_eq!(
        in_the_trash(&tree),
        texts(&[("2", "old one 2"), ("3", "old one 3")])
    );
}

#[test]
fn continuing_after_replace_keeps_a_file_changed_since_beside_the_new_one() {
    let (tree, mut core) = rig("fileops-rerun-replace-changed");
    core.stop();
    let albums = two_albums(&tree);
    fs::write(albums.merged.join("2"), "written after the crash").unwrap();
    cut_off_copy(&core, &albums, &[answered_replace(&albums)]);
    core.restart();
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);

    continued(&mut watcher, "5");

    assert_eq!(
        texts_in(&albums.merged),
        texts(&[
            ("1", "new 1"),
            ("2", "written after the crash"),
            ("2 2", "new 2"),
            ("3", "new 3"),
        ])
    );
}

#[test]
fn continuing_a_copy_cut_off_before_its_answer_asks_again() {
    let (tree, mut core) = rig("fileops-rerun-unanswered");
    core.stop();
    let albums = two_albums(&tree);
    cut_off_copy(&core, &albums, &[]);
    core.restart();
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);
    watcher.until(JOBS, LONG_WAIT, |rows| {
        row(rows, "5").is_some_and(|row| row["phase"] == "interrupted")
    });

    watcher
        .client
        .call("fileops.continue", json!({"job": "5"}))
        .unwrap()
        .unwrap();
    let rows = watcher.until(JOBS, LONG_WAIT, |rows| {
        row(rows, "5").is_some_and(|row| row["phase"] == "asking")
    });
    assert_eq!(row(&rows, "5").unwrap()["ask"]["count"], 3);
    watcher
        .client
        .call("fileops.answer", json!({"job": "5", "all": "replace"}))
        .unwrap()
        .unwrap();
    watcher.until(JOBS, LONG_WAIT, |rows| {
        row(rows, "5").is_some_and(|row| row["phase"] == "done")
    });

    assert_eq!(
        texts_in(&albums.merged),
        texts(&[("1", "new 1"), ("2", "new 2"), ("3", "new 3")])
    );
}

fn retried_with_a_locked_file(name: &str, on_clash: &str) -> (Tree, TwoAlbums) {
    let (tree, core) = rig(name);
    let albums = two_albums(&tree);
    locked(&albums.from.join("2"), true);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);
    let job = started(
        &mut watcher,
        "fileops.copy",
        json!({"sources": [albums.from], "into": albums.into, "window": "w1", "on_clash": on_clash}),
    );
    let first = ended(&mut watcher, &job, true);

    locked(&albums.from.join("2"), false);
    retried(&mut watcher, &job, &first, false);
    (tree, albums)
}

#[test]
fn retrying_after_replace_replaces_what_had_failed() {
    let (tree, albums) = retried_with_a_locked_file("fileops-rerun-retry-replace", "replace");

    assert_eq!(
        texts_in(&albums.merged),
        texts(&[("1", "new 1"), ("2", "new 2"), ("3", "new 3")])
    );
    assert_eq!(
        in_the_trash(&tree),
        texts(&[("1", "old one 1"), ("2", "old one 2"), ("3", "old one 3")])
    );
}

#[test]
fn retrying_after_keep_both_makes_no_second_copy_of_what_landed() {
    let (_tree, albums) = retried_with_a_locked_file("fileops-rerun-retry-both", "keep_both");

    assert_eq!(
        texts_in(&albums.merged),
        texts(&[
            ("1", "old one 1"),
            ("1 2", "new 1"),
            ("2", "old one 2"),
            ("2 2", "new 2"),
            ("3", "old one 3"),
            ("3 2", "new 3"),
        ])
    );
}

#[test]
fn retrying_after_replace_replaces_once_when_old_and_new_look_alike() {
    let (tree, core) = rig("fileops-rerun-retry-alike");
    let albums = two_albums(&tree);
    for name in ["1", "2", "3"] {
        old_file(&albums.from.join(name), &format!("new {name}"));
        old_file(&albums.merged.join(name), &format!("old {name}"));
    }
    locked(&albums.from.join("2"), true);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);
    let job = started(
        &mut watcher,
        "fileops.copy",
        json!({"sources": [albums.from], "into": albums.into, "window": "w1", "on_clash": "replace"}),
    );
    let first = ended(&mut watcher, &job, true);
    locked(&albums.from.join("2"), false);
    retried(&mut watcher, &job, &first, false);

    assert_eq!(
        texts_in(&albums.merged),
        texts(&[("1", "new 1"), ("2", "new 2"), ("3", "new 3")])
    );
    assert_eq!(
        in_the_trash(&tree),
        texts(&[("1", "old 1"), ("2", "old 2"), ("3", "old 3")])
    );
}

fn long_ago(folder: &Path) {
    let then = std::time::UNIX_EPOCH + std::time::Duration::from_secs(LONG_AGO);
    fs::File::open(folder).unwrap().set_modified(then).unwrap();
}

#[test]
fn a_folder_that_landed_beside_a_file_is_finished_there_however_many_tries_it_takes() {
    let (tree, core) = rig("fileops-rerun-retry-folder-beside");
    let from = tree.folder("From").join("Album");
    let album = tree.folder("Into").join("Album");
    fs::create_dir_all(from.join("Disc")).unwrap();
    fs::create_dir_all(album.join("Disc 2")).unwrap();
    for name in ["one", "two"] {
        fs::write(from.join("Disc").join(name), name).unwrap();
    }
    fs::write(from.join("stuck"), "stuck").unwrap();
    fs::write(album.join("Disc"), "a file").unwrap();
    for folder in [&from.join("Disc"), &album.join("Disc 2")] {
        long_ago(folder);
    }
    locked(&from.join("Disc/two"), true);
    locked(&from.join("stuck"), true);
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);
    let job = started(
        &mut watcher,
        "fileops.copy",
        json!({
            "sources": [from],
            "into": tree.home.join("Into"),
            "window": "w1",
            "on_clash": "replace",
        }),
    );
    let first = ended(&mut watcher, &job, true);
    let second = retried(&mut watcher, &job, &first, true);
    locked(&from.join("Disc/two"), false);
    let third = retried(&mut watcher, &job, &second, true);
    locked(&from.join("stuck"), false);
    retried(&mut watcher, &job, &third, false);

    assert_eq!(names_in(&album), ["Disc", "Disc 2", "Disc 3", "stuck"]);
    assert_eq!(names_in(&album.join("Disc 2")), Vec::<String>::new());
    assert_eq!(names_in(&album.join("Disc 3")), ["one", "two"]);
}

#[test]
fn continuing_after_keep_both_makes_no_second_copy_of_what_the_journal_says_landed() {
    let (tree, mut core) = rig("fileops-rerun-continue-both");
    core.stop();
    let albums = two_albums(&tree);
    let beside = albums.merged.join("1 2");
    fs::write(&beside, "new 1").unwrap();
    let mut answered = answered_replace(&albums);
    for clash in answered["clashes"].as_array_mut().unwrap() {
        clash["answer"] = json!("keep_both");
    }
    cut_off_copy(&core, &albums, &[answered]);
    let journal = core.dir.join("state/mars/fileops/5.copy.jsonl");
    let settled = json!({"settled_clash": {
        "source": albums.from.join("1"),
        "landed": {"path": beside, "print": print_of(&beside)},
    }});
    let lines = fs::read_to_string(&journal).unwrap();
    fs::write(&journal, format!("{lines}{settled}\n")).unwrap();
    core.restart();
    let mut watcher = Watcher::new(&core, Role::Ctl);
    watcher.follow(JOBS);

    continued(&mut watcher, "5");

    assert_eq!(
        names_in(&albums.merged),
        ["1", "1 2", "2", "2 2", "3", "3 2"]
    );
}
