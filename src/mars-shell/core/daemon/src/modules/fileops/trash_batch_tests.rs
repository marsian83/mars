use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::super::files::trash::steps::{self, Step};
use super::super::files::trash::{self, TrashPlace};
use super::job::{JobKind, ProblemCode};
use super::tests::{self, Scratch};
use super::undo::{UndoPlan, Undoable};
use super::undo_tests::{noted_trashing_gated, noted_trashing_into, problems, request, undoable};
use super::work::Note;
use super::worker;
use crate::util::fingerprint::Fingerprint;
use crate::util::jobs::PauseGate;

pub(super) struct Drive {
    pub(super) scratch: Scratch,
    pub(super) top: PathBuf,
}

impl Drive {
    pub(super) fn new(name: &str) -> Drive {
        let scratch = Scratch::new(&format!("trash-batch-{name}"));
        let top = scratch.dir("top");
        Drive { scratch, top }
    }

    pub(super) fn files(&self, folder: &str, count: usize) -> Vec<PathBuf> {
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

    pub(super) fn trash(&self) -> PathBuf {
        trash::own_drive_trash(&self.top)
    }

    pub(super) fn names_in(&self, part: &str) -> Vec<String> {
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

pub(super) fn emptied_in_time(folder: &Path) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while fs::read_dir(folder).unwrap().next().is_some() {
        if Instant::now() > deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }
    true
}

pub(super) fn originals(notes: Vec<Note>) -> Vec<PathBuf> {
    undoable(notes)
        .into_iter()
        .filter_map(|item| match item {
            Undoable::Trashed(trashed) => Some(trashed.original),
            _ => None,
        })
        .collect()
}

pub(super) fn rounds(taken: &[Step]) -> Vec<(Step, usize)> {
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

fn saved_over(path: &Path) {
    let new = path.with_extension("new");
    fs::write(&new, "someone else's").unwrap();
    fs::rename(new, path).unwrap();
}

#[test]
fn an_item_swapped_while_its_batch_syncs_is_never_offered_for_deleting_for_good() {
    let drive = Drive::new("swapped-trashless");
    let sources = drive.files("folder", 3);
    let (swapped, trashless) = (sources[0].clone(), sources[1].clone());
    let (work, mut noted, _owner) = tests::work(
        tests::request(JobKind::Trash, &[&swapped, &trashless, &sources[2]], None),
        None,
    );
    let last = sources[2].clone();
    let top = drive.top.clone();
    let work = work.trashing_each_into(move |path| {
        if path == last {
            TrashPlace::Drive { top: top.clone() }
        } else {
            TrashPlace::NoTrashHere {
                why: "network places have no Trash here",
            }
        }
    });
    let saved = swapped.clone();
    steps::on_synced(move || saved_over(&saved));

    worker::run(&work);
    steps::on_synced(|| {});

    let mut notes = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        notes.push(note);
    }
    assert_eq!(
        problems(&notes),
        [
            (ProblemCode::Changed, swapped.clone()),
            (ProblemCode::NoTrashHere, trashless.clone())
        ]
    );
    let offered: Vec<PathBuf> = undoable(notes)
        .iter()
        .filter(|item| item.deletes_for_good())
        .map(|item| item.shown_path().to_path_buf())
        .collect();
    assert_eq!(offered, [trashless]);
    assert_eq!(fs::read_to_string(&swapped).unwrap(), "someone else's");
}

fn saved_over_at_the_second_sync(item: PathBuf, mut swept_at_the_first: Option<PathBuf>) {
    let mut syncs = 0;
    steps::on_synced(move || {
        syncs += 1;
        if let Some(info) = swept_at_the_first.take() {
            fs::remove_file(info).unwrap();
        }
        if syncs == 2 {
            saved_over(&item);
        }
    });
}

#[test]
fn an_item_swapped_while_its_info_file_is_written_a_second_time_stays() {
    for kind in [JobKind::Trash, JobKind::Undo] {
        for name_taken in [true, false] {
            let drive = Drive::new(&format!("swapped-again-{kind:?}-{name_taken}"));
            let item = drive.files("folder", 1).remove(0);
            let plan = (kind == JobKind::Undo).then(|| UndoPlan {
                undoes: Some(JobKind::Copy),
                items: vec![Undoable::Made {
                    path: item.clone(),
                    print: Fingerprint::read(&item).unwrap(),
                    folder: false,
                }],
            });
            fs::create_dir_all(drive.trash().join("files")).unwrap();
            fs::create_dir_all(drive.trash().join("info")).unwrap();
            if name_taken {
                fs::write(drive.trash().join("files/item-000.txt"), "older").unwrap();
            }
            let info = drive.trash().join("info/item-000.txt.trashinfo");
            saved_over_at_the_second_sync(item.clone(), (!name_taken).then_some(info));
            let sources = (kind == JobKind::Trash).then(|| item.clone());

            let notes = noted_trashing_into(
                Some(TrashPlace::Drive {
                    top: drive.top.clone(),
                }),
                tests::request(
                    kind,
                    &sources.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
                    None,
                ),
                plan,
                worker::run,
            );
            steps::on_synced(|| {});

            let case = format!("{kind:?}, name taken: {name_taken}");
            assert_eq!(
                problems(&notes),
                [(ProblemCode::Changed, item.clone())],
                "{case}"
            );
            assert_eq!(
                fs::read_to_string(&item).unwrap(),
                "someone else's",
                "{case}"
            );
            assert!(drive.names_in("info").is_empty(), "{case}");
            assert_eq!(
                drive.names_in("files").len(),
                usize::from(name_taken),
                "{case}"
            );
        }
    }
}
