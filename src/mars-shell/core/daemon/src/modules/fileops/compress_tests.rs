use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc;

use super::job::{JobId, JobKind, ProblemCode, Request};
use super::tests::{Scratch, problems};
use super::undo::{UndoPlan, Undoable};
use super::undo_tests::forget_trashed_from;
use super::work::{Controls, Note, Work};
use super::worker;
use crate::util::jobs::{PauseGate, StopOnDrop};

const NO_ACCESS: u32 = 0o000;
const OWNER_READ_WRITE: u32 = 0o600;

fn compress(sources: &[PathBuf]) -> Request {
    Request {
        kind: JobKind::Compress,
        sources: sources.to_vec(),
        into: None,
        window: None,
        on_clash: None,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: Vec::new(),
        permissions: None,
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    }
}

fn ran(request: Request, plan: Option<UndoPlan>) -> Vec<Note> {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let handle = runtime.handle().clone();
    let (notes, mut noted) = tokio::sync::mpsc::unbounded_channel();
    let (_answers, answered) = mpsc::channel();
    let owner = StopOnDrop::default();
    let stop = owner.flag();
    let running = std::thread::spawn(move || {
        let controls = Controls {
            stop,
            pause: PauseGate::default(),
            answers: answered,
            notes,
        };
        let work = Work::new(JobId(1), request, Arc::default(), controls).with_runtime(handle);
        let work = match plan {
            Some(plan) => work.for_job(None, Some(Arc::new(plan))),
            None => work,
        };
        worker::run(&work);
    });
    let mut seen = Vec::new();
    while let Some((_, note)) = noted.blocking_recv() {
        seen.push(note);
    }
    running.join().unwrap();
    seen
}

fn undone(notes: Vec<Note>) -> Vec<Note> {
    let items: Vec<Undoable> = notes
        .into_iter()
        .filter_map(|note| match note {
            Note::Undoable(item) => Some(item),
            _ => None,
        })
        .collect();
    assert_eq!(items.len(), 1);
    let plan = UndoPlan {
        undoes: Some(JobKind::Compress),
        items,
    };
    ran(
        Request {
            kind: JobKind::Undo,
            ..compress(&[])
        },
        Some(plan),
    )
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn entries(archive: &Path) -> Vec<String> {
    let listed = Command::new("bsdtar")
        .arg("-tf")
        .arg(archive)
        .output()
        .unwrap();
    assert!(listed.status.success());
    let mut entries: Vec<String> = String::from_utf8(listed.stdout)
        .unwrap()
        .lines()
        .map(|line| line.trim_end_matches('/').to_string())
        .collect();
    entries.sort();
    entries
}

#[test]
fn a_folder_becomes_its_zip_beside_it_without_its_pipe_and_undo_takes_the_zip() {
    let scratch = Scratch::new("compress-folder");
    let folder = scratch.dir("here");
    fs::create_dir_all(folder.join("photos/sub")).unwrap();
    fs::write(folder.join("photos/a.txt"), "a").unwrap();
    fs::write(folder.join("photos/sub/b.txt"), "b").unwrap();
    let made = Command::new("mkfifo")
        .arg(folder.join("photos/pipe"))
        .status()
        .unwrap();
    assert!(made.success());

    let notes = ran(compress(&[folder.join("photos")]), None);

    assert_eq!(problems(&notes), [ProblemCode::Special]);
    assert_eq!(names(&folder), ["photos", "photos.zip"]);
    assert_eq!(
        entries(&folder.join("photos.zip")),
        ["photos", "photos/a.txt", "photos/sub", "photos/sub/b.txt"]
    );

    let notes = undone(notes);

    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(names(&folder), ["photos"]);
    forget_trashed_from(&scratch.0);
}

#[test]
fn several_items_make_an_archive_numbered_when_taken_and_odd_names_go_in_as_they_are() {
    let scratch = Scratch::new("compress-several");
    let folder = scratch.dir("here");
    fs::write(folder.join("-dash.txt"), "d").unwrap();
    fs::write(folder.join("@at.txt"), "a").unwrap();
    fs::write(folder.join("Archive.zip"), "taken").unwrap();
    let sources = [folder.join("-dash.txt"), folder.join("@at.txt")];

    let notes = ran(compress(&sources), None);

    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(
        names(&folder),
        ["-dash.txt", "@at.txt", "Archive 2.zip", "Archive.zip"]
    );
    assert_eq!(
        entries(&folder.join("Archive 2.zip")),
        ["-dash.txt", "@at.txt"]
    );
    assert_eq!(
        fs::read_to_string(folder.join("Archive.zip")).unwrap(),
        "taken"
    );
}

#[test]
fn an_item_gone_before_the_job_leaves_no_zip_and_no_temp_folder() {
    let scratch = Scratch::new("compress-gone");
    let folder = scratch.dir("here");
    fs::write(folder.join("kept.txt"), "k").unwrap();

    let notes = ran(compress(&[folder.join("gone.txt")]), None);

    assert!(!problems(&notes).is_empty());
    assert_eq!(names(&folder), ["kept.txt"]);
}

#[test]
fn an_unreadable_file_stops_the_tool_so_no_zip_is_kept() {
    let scratch = Scratch::new("compress-unreadable");
    let folder = scratch.dir("here");
    fs::create_dir_all(folder.join("docs/later")).unwrap();
    fs::write(folder.join("docs/later/kept.txt"), "k").unwrap();
    fs::write(folder.join("docs/secret"), "s").unwrap();
    fs::set_permissions(
        folder.join("docs/secret"),
        fs::Permissions::from_mode(NO_ACCESS),
    )
    .unwrap();

    let notes = ran(compress(&[folder.join("docs")]), None);

    fs::set_permissions(
        folder.join("docs/secret"),
        fs::Permissions::from_mode(OWNER_READ_WRITE),
    )
    .unwrap();
    assert_eq!(problems(&notes), [ProblemCode::Failed]);
    assert_eq!(names(&folder), ["docs"]);
}

#[test]
fn a_name_that_is_not_utf8_goes_in_and_a_gone_item_is_left_out_of_the_rest() {
    let scratch = Scratch::new("compress-raw-name");
    let folder = scratch.dir("here");
    let raw = OsStr::from_bytes(b"raw\xff.txt");
    fs::write(folder.join(raw), "r").unwrap();
    fs::write(folder.join("kept.txt"), "k").unwrap();
    let sources = [
        folder.join(raw),
        folder.join("gone.txt"),
        folder.join("kept.txt"),
    ];

    let notes = ran(compress(&sources), None);

    assert_eq!(problems(&notes), [ProblemCode::Failed]);
    let listed = Command::new("7z")
        .args(["l", "-ba", "-slt"])
        .arg(folder.join("Archive.zip"))
        .output()
        .unwrap();
    assert!(listed.status.success());
    let paths: Vec<&[u8]> = listed
        .stdout
        .split(|byte| *byte == b'\n')
        .filter_map(|line| line.strip_prefix(b"Path = "))
        .collect();
    assert_eq!(paths, [&b"raw\xff.txt"[..], b"kept.txt"]);
}
