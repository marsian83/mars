use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use super::super::files::trash::steps::{self, Step};
use super::super::files::trash::{self, TrashPlace};
use super::job::{JobKind, ProblemCode};
use super::tests::Scratch;
use super::undo::Undoable;
use super::undo_tests::{noted_trashing_gated, noted_trashing_into, problems, request, undoable};
use super::work::Note;
use super::worker;
use crate::util::jobs::PauseGate;

const FILES_THE_CORE_MAY_OPEN: usize = 1024;
const FILES_THE_CORE_HOLDS_ANYWAY: usize = 128;
const BIG_JOBS_AT_ONCE: usize = 7;

struct Drive {
    scratch: Scratch,
    top: PathBuf,
}

impl Drive {
    fn new(name: &str) -> Drive {
        let scratch = Scratch::new(&format!("trash-batch-{name}"));
        let top = scratch.dir("top");
        Drive { scratch, top }
    }

    fn files(&self, folder: &str, count: usize) -> Vec<PathBuf> {
        let folder = self.top.join(folder);
        fs::create_dir_all(&folder).unwrap();
        (0..count)
            .map(|at| {
                let path = folder.join(format!("item-{at:03}.txt"));
                fs::write(&path, at.to_string()).unwrap();
                path
            })
            .collect()
    }

    fn trash(&self) -> PathBuf {
        trash::own_drive_trash(&self.top)
    }

    fn names_in(&self, part: &str) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.trash().join(part))
            .map(|found| {
                found
                    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn trashed(&self, sources: &[PathBuf]) -> Vec<Note> {
        steps::taken();
        noted_trashing_into(
            Some(TrashPlace::Drive {
                top: self.top.clone(),
            }),
            request(JobKind::Trash, sources.to_vec(), None),
            None,
            worker::run,
        )
    }
}

impl Drop for Drive {
    fn drop(&mut self) {
        let Ok(found) = fs::read_dir(&self.scratch.0) else {
            return;
        };
        for entry in found.flatten() {
            writable_again(&entry.path());
        }
    }
}

fn writable_again(path: &Path) {
    if path.is_dir() && !path.is_symlink() {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).ok();
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            writable_again(&entry.path());
        }
    }
}

fn emptied_in_time(folder: &Path) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while fs::read_dir(folder).unwrap().next().is_some() {
        if Instant::now() > deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }
    true
}

fn originals(notes: Vec<Note>) -> Vec<PathBuf> {
    undoable(notes)
        .into_iter()
        .filter_map(|item| match item {
            Undoable::Trashed(trashed) => Some(trashed.original),
            _ => None,
        })
        .collect()
}

fn rounds(taken: &[Step]) -> Vec<(Step, usize)> {
    let mut rounds: Vec<(Step, usize)> = Vec::new();
    for step in taken {
        match rounds.last_mut() {
            Some((last, count)) if last == step => *count += 1,
            _ => rounds.push((*step, 1)),
        }
    }
    rounds
}

fn info_names(count: usize) -> Vec<String> {
    (0..count)
        .map(|at| format!("item-{at:03}.txt.trashinfo"))
        .collect()
}

#[test]
fn many_items_go_to_the_trash_in_batches_each_made_durable_before_any_of_it_moves() {
    let drive = Drive::new("rounds");
    let sources = drive.files("folder", 600);
    steps::side_by_side_taken();

    let notes = drive.trashed(&sources);

    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(
        rounds(&steps::taken()),
        [
            (Step::Synced, 128),
            (Step::Moved, 128),
            (Step::Synced, 128),
            (Step::Moved, 128),
            (Step::Synced, 128),
            (Step::Moved, 128),
            (Step::Synced, 128),
            (Step::Moved, 128),
            (Step::Synced, 88),
            (Step::Moved, 88),
        ]
    );
    assert_eq!(steps::side_by_side_taken(), [64, 64, 64, 64, 44]);
    assert_eq!(originals(notes), sources);
    assert_eq!(drive.names_in("info"), info_names(600));
    assert_eq!(drive.names_in("files").len(), 600);
}

fn open_files_under(folder: &Path) -> usize {
    fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|held| fs::read_link(held.ok()?.path()).ok())
        .filter(|file| file.starts_with(folder))
        .count()
}

#[test]
fn several_big_moves_to_the_trash_at_once_stay_under_the_open_file_limit() {
    let drive = Drive::new("open-files");
    let sources = drive.files("folder", 600);
    let info = drive.trash().join("info");
    let most = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&most);
    steps::on_synced(move || {
        seen.fetch_max(open_files_under(&info), Ordering::Relaxed);
    });

    let notes = drive.trashed(&sources);
    steps::on_synced(|| {});

    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    let room = (FILES_THE_CORE_MAY_OPEN - FILES_THE_CORE_HOLDS_ANYWAY) / BIG_JOBS_AT_ONCE;
    let most = most.load(Ordering::Relaxed);
    assert!(most > 0 && most <= room, "{most} of {room}");
}

#[test]
fn an_item_that_cannot_move_mid_batch_is_the_only_problem_and_leaves_no_info_behind() {
    let drive = Drive::new("stuck");
    let mut sources = drive.files("free", 4);
    let stuck = drive.files("stuck", 1).remove(0);
    sources.insert(2, stuck.clone());
    fs::set_permissions(drive.top.join("stuck"), fs::Permissions::from_mode(0o500)).unwrap();

    let notes = drive.trashed(&sources);

    assert_eq!(problems(&notes), [(ProblemCode::Denied, stuck.clone())]);
    let moved: Vec<PathBuf> = sources
        .iter()
        .filter(|path| **path != stuck)
        .cloned()
        .collect();
    assert_eq!(originals(notes), moved);
    assert!(stuck.exists());
    assert_eq!(
        drive.names_in("info"),
        [0, 1, 2, 3].map(|at| format!("item-{at:03}.txt.trashinfo"))
    );
    assert_eq!(
        rounds(&steps::taken()),
        [(Step::Synced, 5), (Step::Moved, 4)]
    );
}

#[test]
fn a_name_taken_in_files_mid_batch_moves_under_the_next_number() {
    let drive = Drive::new("taken");
    let sources = drive.files("folder", 3);
    fs::create_dir_all(drive.trash().join("files")).unwrap();
    fs::create_dir_all(drive.trash().join("info")).unwrap();
    fs::write(
        drive.trash().join("files/item-001.txt"),
        "left without info",
    )
    .unwrap();

    let notes = drive.trashed(&sources);

    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(originals(notes), sources);
    assert_eq!(
        drive.names_in("info"),
        [
            "item-000.txt.trashinfo",
            "item-001.txt.2.trashinfo",
            "item-002.txt.trashinfo"
        ]
    );
    let info = fs::read_to_string(drive.trash().join("info/item-001.txt.2.trashinfo")).unwrap();
    assert!(info.contains("\nPath=folder/item-001.txt\n"), "{info}");
    assert_eq!(
        fs::read_to_string(drive.trash().join("files/item-001.txt")).unwrap(),
        "left without info"
    );
}

#[test]
fn info_files_that_cannot_be_written_leave_every_item_in_place_with_one_problem_each() {
    let drive = Drive::new("no-info");
    let sources = drive.files("folder", 3);
    fs::create_dir_all(drive.trash().join("files")).unwrap();
    fs::create_dir_all(drive.trash().join("info")).unwrap();
    fs::set_permissions(
        drive.trash().join("info"),
        fs::Permissions::from_mode(0o500),
    )
    .unwrap();

    let notes = drive.trashed(&sources);

    let failed: Vec<PathBuf> = problems(&notes).into_iter().map(|(_, path)| path).collect();
    assert_eq!(failed, sources);
    assert!(originals(notes).is_empty());
    assert!(sources.iter().all(|path| path.exists()));
    assert!(drive.names_in("files").is_empty());
    assert!(steps::taken().is_empty());
}

#[test]
#[ignore = "timing on a real disk: cargo test -- --ignored --nocapture trash_timing"]
fn trash_timing_of_many_small_files_one_by_one_and_in_batches() {
    let count = std::env::var("MARS_TRASH_TIMING_COUNT")
        .ok()
        .and_then(|count| count.parse().ok())
        .unwrap_or(10_000);
    let one_by_one = Drive::new("timing-one-by-one");
    let sources = one_by_one.files("folder", count);
    let place = TrashPlace::Drive {
        top: one_by_one.top.clone(),
    };
    let started = Instant::now();
    for path in &sources {
        let usable = trash::usable_in(place.clone(), path).unwrap();
        trash::trashed(path, &usable).unwrap();
    }
    let alone = started.elapsed();

    let batched = Drive::new("timing-batched");
    let sources = batched.files("folder", count);
    let started = Instant::now();
    let notes = batched.trashed(&sources);
    let together = started.elapsed();

    assert!(problems(&notes).is_empty());
    assert_eq!(batched.names_in("files").len(), count);
    eprintln!("{count} items: one by one {alone:.2?}, in batches {together:.2?}");
}

#[test]
fn a_paused_batch_keeps_no_info_file_and_trashes_every_item_after_resume() {
    let drive = Drive::new("paused");
    let sources = drive.files("folder", 5);
    let pause = PauseGate::default();
    let (paused, seen) = mpsc::channel();
    let watcher = thread::spawn({
        let pause = pause.clone();
        let info = drive.trash().join("info");
        move || {
            seen.recv().unwrap();
            let emptied = emptied_in_time(&info);
            pause.resume();
            emptied
        }
    });
    let mut pausing = Some((pause.clone(), paused));
    steps::on_synced(move || {
        if let Some((pause, paused)) = pausing.take() {
            pause.pause();
            paused.send(()).unwrap();
        }
    });

    let notes = noted_trashing_gated(
        Some(TrashPlace::Drive {
            top: drive.top.clone(),
        }),
        request(JobKind::Trash, sources.clone(), None),
        None,
        pause,
        worker::run,
    );
    steps::on_synced(|| {});

    assert!(watcher.join().unwrap(), "info files stayed while paused");
    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(originals(notes), sources);
    assert_eq!(drive.names_in("info"), info_names(5));
    assert_eq!(drive.names_in("files").len(), 5);
}

#[test]
fn an_item_saved_under_its_name_while_the_batch_was_made_durable_stays_where_it_is() {
    let drive = Drive::new("swapped-while-syncing");
    let sources = drive.files("folder", 1);
    let chosen = sources[0].clone();
    let saved = drive.top.join("saved.txt");
    fs::write(&saved, "saved since").unwrap();
    let to = chosen.clone();
    steps::on_synced(move || {
        fs::rename(&saved, &to).ok();
    });

    let notes = drive.trashed(&sources);
    steps::on_synced(|| {});

    assert_eq!(problems(&notes), [(ProblemCode::Changed, chosen.clone())]);
    assert_eq!(fs::read_to_string(&chosen).unwrap(), "saved since");
    assert!(drive.names_in("files").is_empty());
    assert!(drive.names_in("info").is_empty());
}
