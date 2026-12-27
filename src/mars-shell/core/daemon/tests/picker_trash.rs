#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::os::unix::fs::symlink;
use std::time::{Duration, Instant};

use common::files::{Tree, Watcher};
use mars_core_proto::Role;
use serde_json::{Value, json};

const PICKER: &str = "picker-1";
const AT_ONCE: Duration = Duration::from_millis(500);
const TRIES: usize = 10;

fn picker(tree: &Tree) -> (common::Core, Watcher) {
    let core = tree.core_with_modules("files,fileops", &[], &[]);
    let watcher = Watcher::new(&core, Role::Ctl);
    (core, watcher)
}

fn trashed(watcher: &mut Watcher, paths: &Value) -> Value {
    watcher.job_ended("fileops.trash", json!({"paths": paths, "window": PICKER}))
}

fn undone(watcher: &mut Watcher, row: &Value) -> Value {
    watcher.job_ended(
        "fileops.undo",
        json!({"undo": row["undo"], "window": PICKER}),
    )
}

fn problems(row: &Value) -> Vec<(String, String)> {
    row["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| {
            (
                problem["code"].as_str().unwrap().to_string(),
                problem["path"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn text(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn a_picker_trash_of_one_file_ends_at_once_with_an_undo_for_its_toast() {
    let tree = Tree::new("picker-trash-fast");
    let folder = tree.folder("Bin");
    fs::write(folder.join("a b.txt"), "a").unwrap();
    let (_core, mut watcher) = picker(&tree);
    let mut took = Vec::new();
    while took.last().is_none_or(|last| *last >= AT_ONCE) {
        assert!(took.len() < TRIES, "never at once: {took:?}");
        let timed = folder.join(format!("{}.txt", took.len()));
        fs::write(&timed, "t").unwrap();
        let started = Instant::now();
        trashed(&mut watcher, &json!([timed]));
        took.push(started.elapsed());
    }

    let row = trashed(&mut watcher, &json!([folder.join("a b.txt")]));

    assert_eq!(row["phase"], "done");
    assert_eq!(row["window"], PICKER);
    assert_eq!(row["source_count"], 1);
    assert!(problems(&row).is_empty());
    assert!(row["undo"].is_string());
    let trash = tree.home.join(".local/share/Trash");
    let info = fs::read_to_string(trash.join("info/a b.txt.trashinfo")).unwrap();
    assert!(info.starts_with("[Trash Info]\n"), "{info}");
    assert!(
        info.contains(&format!("Path={}/a%20b.txt\n", folder.display())),
        "{info}"
    );
    assert!(info.contains("DeletionDate=2"), "{info}");
    assert!(!folder.join("a b.txt").exists());

    let back = undone(&mut watcher, &row);

    assert_eq!(back["phase"], "done");
    assert!(problems(&back).is_empty());
    assert_eq!(fs::read_to_string(folder.join("a b.txt")).unwrap(), "a");
    assert!(!trash.join("info/a b.txt.trashinfo").exists());
    let again = watcher
        .client
        .call(
            "fileops.undo",
            json!({"undo": row["undo"], "window": PICKER}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(again.code, "not_found");
}

#[test]
fn undo_puts_back_only_what_it_trashed_and_leaves_the_rest_in_the_trash() {
    let tree = Tree::new("picker-undo");
    let first = tree.folder("First");
    let second = tree.folder("Second");
    fs::write(first.join("report.pdf"), "first").unwrap();
    fs::write(second.join("report.pdf"), "second").unwrap();
    let (_core, mut watcher) = picker(&tree);
    let trash = tree.home.join(".local/share/Trash");
    let early = trashed(&mut watcher, &json!([first.join("report.pdf")]));
    fs::remove_file(trash.join("files/report.pdf")).unwrap();
    fs::remove_file(trash.join("info/report.pdf.trashinfo")).unwrap();
    trashed(&mut watcher, &json!([second.join("report.pdf")]));

    let stale = undone(&mut watcher, &early);

    assert_eq!(
        problems(&stale),
        [("changed".into(), text(&first.join("report.pdf")))]
    );
    assert!(!first.join("report.pdf").exists());
    assert_eq!(
        fs::read_to_string(trash.join("files/report.pdf")).unwrap(),
        "second"
    );

    let gone = tree.folder("Gone");
    fs::write(gone.join("x.txt"), "x").unwrap();
    fs::write(first.join("y.txt"), "y").unwrap();
    let both = trashed(
        &mut watcher,
        &json!([gone.join("x.txt"), first.join("y.txt")]),
    );
    fs::remove_dir(&gone).unwrap();

    let partial = undone(&mut watcher, &both);

    assert_eq!(
        problems(&partial),
        [("failed".into(), text(&gone.join("x.txt")))]
    );
    assert_eq!(fs::read_to_string(first.join("y.txt")).unwrap(), "y");
    assert_eq!(fs::read_to_string(trash.join("files/x.txt")).unwrap(), "x");
    assert!(trash.join("info/x.txt.trashinfo").exists());
}

#[test]
fn undo_onto_a_name_taken_since_leaves_the_item_in_the_trash_and_the_new_file_alone() {
    let tree = Tree::new("picker-undo-taken");
    let folder = tree.folder("Docs");
    fs::write(folder.join("notes.txt"), "old").unwrap();
    fs::write(folder.join("plan.txt"), "plan").unwrap();
    let (_core, mut watcher) = picker(&tree);
    let trash = tree.home.join(".local/share/Trash");
    let row = trashed(
        &mut watcher,
        &json!([folder.join("notes.txt"), folder.join("plan.txt")]),
    );
    fs::write(folder.join("notes.txt"), "new").unwrap();

    let back = undone(&mut watcher, &row);

    assert_eq!(
        problems(&back),
        [("exists".into(), text(&folder.join("notes.txt")))]
    );
    assert_eq!(fs::read_to_string(folder.join("notes.txt")).unwrap(), "new");
    assert_eq!(fs::read_to_string(folder.join("plan.txt")).unwrap(), "plan");
    assert_eq!(
        fs::read_to_string(trash.join("files/notes.txt")).unwrap(),
        "old"
    );
    assert!(trash.join("info/notes.txt.trashinfo").exists());
}

#[test]
fn a_selection_holding_the_trash_moves_the_rest_and_keeps_the_refused_one() {
    let tree = Tree::new("picker-refuse");
    let data = tree.home.join(".local/share");
    fs::create_dir_all(&data).unwrap();
    let folder = tree.folder("Odd");
    fs::write(folder.join("plain.txt"), "p").unwrap();
    let fifo = folder.join("log.txt");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    let (_core, mut watcher) = picker(&tree);

    let row = trashed(&mut watcher, &json!([data, folder.join("plain.txt")]));

    assert_eq!(problems(&row), [("no_trash".into(), text(&data))]);
    assert!(row["forever"].is_null());
    assert_eq!(row["trashless"], 0);
    assert!(row["undo"].is_string());
    assert!(data.is_dir());
    assert!(!folder.join("plain.txt").exists());
    let started = Instant::now();
    let peek = watcher
        .client
        .call("files.peek", json!({"path": fifo}))
        .unwrap();
    assert!(peek.is_err());
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn deleting_a_folder_never_follows_its_symlinks() {
    let tree = Tree::new("picker-delete");
    let outside = tree.folder("Outside");
    fs::write(outside.join("precious.txt"), "keep").unwrap();
    let doomed = tree.folder("Doomed");
    symlink(&outside, doomed.join("link")).unwrap();
    let link = tree.folder("Links").join("link");
    symlink(&outside, &link).unwrap();
    let (_core, mut watcher) = picker(&tree);

    let row = watcher.job_ended(
        "fileops.delete",
        json!({"paths": [doomed, format!("{}/", link.display())], "window": PICKER}),
    );

    assert_eq!(row["phase"], "done");
    assert!(problems(&row).is_empty());
    assert!(!doomed.exists());
    assert!(link.symlink_metadata().is_err());
    assert_eq!(
        fs::read_to_string(outside.join("precious.txt")).unwrap(),
        "keep"
    );
    let climbing = watcher
        .client
        .call(
            "fileops.delete",
            json!({"paths": [outside.join("..")], "window": PICKER}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(climbing.code, "bad_request");
    assert!(outside.join("precious.txt").exists());
}

#[test]
fn new_folders_are_numbered_and_each_answers_an_undo() {
    let tree = Tree::new("picker-new-folder");
    let folder = tree.folder("Ops");
    let (_core, mut watcher) = picker(&tree);
    let made = |watcher: &mut Watcher| {
        watcher
            .client
            .call(
                "fileops.new_folder",
                json!({"folder": folder, "window": PICKER}),
            )
            .unwrap()
            .unwrap()
    };

    let first = made(&mut watcher);
    let second = made(&mut watcher);

    assert_eq!(first["path"], text(&folder.join("New folder")));
    assert_eq!(second["path"], text(&folder.join("New folder 2")));
    assert!(second["undo"].is_string());
    let row = watcher.job_ended(
        "fileops.undo",
        json!({"undo": second["undo"], "window": PICKER}),
    );
    assert!(problems(&row).is_empty());
    assert!(!folder.join("New folder 2").exists());
    assert!(folder.join("New folder").is_dir());
}

#[test]
fn a_picker_trash_never_waits_behind_an_explorer_job_asking_on_the_same_drive() {
    let tree = Tree::new("picker-trash-beside-asking");
    let from = tree.folder("From");
    let into = tree.folder("Into");
    fs::write(from.join("report.txt"), "new").unwrap();
    fs::write(into.join("report.txt"), "old").unwrap();
    fs::write(into.join("old draft.txt"), "draft").unwrap();
    let (_core, mut watcher) = picker(&tree);
    watcher.follow("fileops.jobs");
    let copying = watcher
        .client
        .call(
            "fileops.copy",
            json!({"sources": [from.join("report.txt")], "into": into, "window": "files-9-1"}),
        )
        .unwrap()
        .unwrap();
    let copying = copying["job"].clone();
    watcher.until("fileops.jobs", Duration::from_secs(10), |rows| {
        rows.as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == copying && row["phase"] == "asking")
    });

    let started = watcher
        .client
        .call(
            "fileops.trash",
            json!({"paths": [into.join("old draft.txt")], "window": PICKER}),
        )
        .unwrap()
        .unwrap();
    let row = watcher.ended(&started["job"]);

    assert_eq!(row["phase"], "done");
    assert!(!into.join("old draft.txt").exists());
}

#[test]
fn undo_into_a_folder_deleted_since_says_the_item_stays_in_the_trash() {
    let tree = Tree::new("picker-undo-folder-gone");
    let folder = tree.folder("Gone");
    fs::write(folder.join("notes.txt"), "old").unwrap();
    let (_core, mut watcher) = picker(&tree);
    let trash = tree.home.join(".local/share/Trash");
    let row = trashed(&mut watcher, &json!([folder.join("notes.txt")]));
    fs::remove_dir(&folder).unwrap();

    let back = undone(&mut watcher, &row);

    assert_eq!(
        problems(&back),
        [("failed".into(), text(&folder.join("notes.txt")))]
    );
    let told = back["problems"][0]["msg"].as_str().unwrap();
    assert!(told.contains("stays in the Trash"), "{told}");
    assert_eq!(
        fs::read_to_string(trash.join("files/notes.txt")).unwrap(),
        "old"
    );
}

#[test]
fn a_queued_delete_forever_keeps_a_file_saved_under_its_name_while_it_waited() {
    let tree = Tree::new("picker-delete-queued");
    let from = tree.folder("From");
    let into = tree.folder("Into");
    fs::write(from.join("report.txt"), "new").unwrap();
    fs::write(into.join("report.txt"), "old").unwrap();
    let draft = into.join("draft.txt");
    fs::write(&draft, "chosen for deleting").unwrap();
    let (_core, mut watcher) = picker(&tree);
    watcher.follow("fileops.jobs");
    let copying = watcher
        .client
        .call(
            "fileops.copy",
            json!({"sources": [from.join("report.txt")], "into": into, "window": "files-9-1"}),
        )
        .unwrap()
        .unwrap()["job"]
        .clone();
    watcher.until("fileops.jobs", Duration::from_secs(10), |rows| {
        rows.as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == copying && row["phase"] == "asking")
    });
    let deleting = watcher
        .client
        .call(
            "fileops.delete",
            json!({"paths": [&draft], "window": PICKER}),
        )
        .unwrap()
        .unwrap()["job"]
        .clone();
    watcher.until("fileops.jobs", Duration::from_secs(10), |rows| {
        rows.as_array()
            .unwrap()
            .iter()
            .any(|row| row["id"] == deleting && row["phase"] == "queued")
    });
    fs::write(into.join("draft.txt.saving"), "saved since").unwrap();
    fs::rename(into.join("draft.txt.saving"), &draft).unwrap();

    watcher
        .client
        .call("fileops.answer", json!({"job": copying, "all": "skip"}))
        .unwrap()
        .unwrap();
    let row = watcher.ended(&deleting);

    assert_eq!(problems(&row), [("changed".into(), text(&draft))]);
    assert_eq!(fs::read_to_string(&draft).unwrap(), "saved since");
}
