use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::super::trash::lookup::TrashRoot;
use super::job::{JobKind, ProblemCode, Request};
use super::purging;
use super::tests::{Scratch, problems, work};
use mars_core_testkit::DeadMount;

fn empty_every_trash() -> Request {
    Request {
        kind: JobKind::Empty,
        sources: Vec::new(),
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

fn trash_with_one_item(top: &Path) -> PathBuf {
    let uid = rustix::process::getuid().as_raw();
    let trash = top.join(format!(".Trash-{uid}"));
    fs::create_dir_all(trash.join("files")).unwrap();
    fs::create_dir_all(trash.join("info")).unwrap();
    fs::write(trash.join("files/a.txt"), "a").unwrap();
    fs::write(
        trash.join("info/a.txt.trashinfo"),
        "[Trash Info]\nPath=a.txt\n",
    )
    .unwrap();
    trash
}

#[test]
fn a_leftover_trash_on_a_dead_mount_is_skipped_and_every_other_trash_is_still_emptied() {
    let scratch = Scratch::new("empty-dead");
    let Ok(mount) = DeadMount::new(&scratch.0.join("mount")) else {
        eprintln!("no FUSE here, skipped");
        return;
    };
    let stick = scratch.dir("stick");
    let trash = trash_with_one_item(&stick);
    let roots = vec![TrashRoot::leftovers(&mount.path), TrashRoot::drive(&stick)];
    let (work, mut noted, _owner) = work(empty_every_trash(), None);
    let (ended, emptied) = mpsc::channel();
    let started = Instant::now();
    thread::spawn(move || ended.send(purging::emptied_in_turn(&work, roots).is_ok()));

    assert_eq!(emptied.recv_timeout(Duration::from_secs(10)), Ok(true));
    assert!(started.elapsed() < Duration::from_secs(5));
    let mut notes = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        notes.push(note);
    }
    assert_eq!(problems(&notes), [ProblemCode::Unavailable]);
    assert_eq!(fs::read_dir(trash.join("files")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(trash.join("info")).unwrap().count(), 0);
    assert_eq!(mount.stuck_after_leaving(), 0);
}
