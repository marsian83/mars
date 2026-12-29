use std::fs;

use super::super::files::trash::steps::{self, Step};
use super::super::files::trash::{self, TrashPlace};
use super::crash_tests::names_in;
use super::job::JobKind;
use super::tests::{self, Scratch};
use super::undo::{UndoPlan, Undoable};
use super::undo_tests::{noted_trashing_into, problems, request, undoable};
use super::worker;

fn name(item: usize) -> String {
    format!("item-{item:03}.txt")
}

struct Folders {
    scratch: Scratch,
    items: usize,
}

impl Folders {
    fn new(name_: &str, items: usize) -> Folders {
        let scratch = Scratch::new(&format!("together-{name_}"));
        let (from, into) = (scratch.dir("from"), scratch.dir("top/into"));
        for item in 0..items {
            fs::write(from.join(name(item)), "new").unwrap();
            fs::write(into.join(name(item)), "old").unwrap();
        }
        Folders { scratch, items }
    }

    fn place(&self) -> TrashPlace {
        TrashPlace::Drive {
            top: self.scratch.join("top"),
        }
    }

    fn copy(&self, into: &str) -> super::job::Request {
        let sources = (0..self.items).map(|item| self.scratch.join("from").join(name(item)));
        request(
            JobKind::Copy,
            sources.collect(),
            Some(&self.scratch.join(into)),
        )
    }

    fn trashed_names(&self, part: &str) -> usize {
        names_in(&trash::own_drive_trash(&self.scratch.join("top")).join(part)).len()
    }
}

fn counted(taken: &[Step]) -> Vec<(Step, usize)> {
    let mut rounds: Vec<(Step, usize)> = Vec::new();
    for step in taken {
        match rounds.last_mut() {
            Some((last, count)) if last == step => *count += 1,
            _ => rounds.push((*step, 1)),
        }
    }
    rounds
}

#[test]
fn undoing_a_copy_of_many_writes_their_info_files_together() {
    let folders = Folders::new("undo", 300);
    fs::create_dir_all(folders.scratch.join("top/fresh")).unwrap();
    let copy = folders.copy("top/fresh");
    let items: Vec<Undoable> = undoable(noted_trashing_into(None, copy, None, worker::run));
    let edited = folders.scratch.join("top/fresh").join(name(7));
    fs::write(&edited, "edited since").unwrap();
    let plan = UndoPlan {
        undoes: Some(JobKind::Copy),
        items,
    };
    let saved = folders.scratch.join("top/fresh").join(name(9));
    let mut saving = Some(saved.clone());
    steps::on_synced(move || {
        if let Some(saved) = saving.take() {
            fs::write(saved, "saved while the batch was synced").unwrap();
        }
    });
    steps::taken();

    let undo = tests::request(JobKind::Undo, &[], None);
    let notes = noted_trashing_into(Some(folders.place()), undo, Some(plan), worker::run);

    assert_eq!(
        counted(&steps::taken()),
        [
            (Step::Synced, 127),
            (Step::Moved, 126),
            (Step::Synced, 128),
            (Step::Moved, 128),
            (Step::Synced, 44),
            (Step::Moved, 44),
        ]
    );
    assert_eq!(problems(&notes).len(), 2);
    assert!(edited.exists() && saved.exists());
    assert_eq!(folders.trashed_names("files"), 298);
    assert_eq!(folders.trashed_names("info"), 298);
}

#[test]
fn undo_after_a_cancel_between_renames_brings_back_just_the_moved_files() {
    let folders = Folders::new("cancel-midway", 6);
    let from = folders.scratch.join("from");
    let sources: Vec<_> = (0..6).map(|item| from.join(name(item))).collect();
    let sources: Vec<&std::path::Path> = sources.iter().map(std::path::PathBuf::as_path).collect();
    let (work, mut noted, owner) =
        tests::work(tests::request(JobKind::Trash, &sources, None), None);
    let work = work.trashing_into(folders.place());
    let stop = owner.flag();
    let mut moved = 0;
    steps::on_moved(move || {
        moved += 1;
        if moved == 3 {
            stop.set();
        }
    });

    worker::run(&work);
    steps::on_moved(|| {});

    assert_eq!(names_in(&from).len(), 3);
    assert_eq!(folders.trashed_names("info"), 3);
    let mut notes = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        notes.push(note);
    }
    let plan = UndoPlan {
        undoes: Some(JobKind::Trash),
        items: undoable(notes),
    };
    let undone = noted_trashing_into(
        Some(folders.place()),
        request(JobKind::Undo, Vec::new(), None),
        Some(plan),
        worker::run,
    );

    assert!(problems(&undone).is_empty(), "{:?}", problems(&undone));
    assert_eq!(names_in(&from).len(), 6);
    assert_eq!(folders.trashed_names("files"), 0);
    assert_eq!(folders.trashed_names("info"), 0);
}

#[test]
fn a_cancel_while_info_files_are_written_leaves_every_file_where_it_was() {
    let folders = Folders::new("cancel", 10);
    let sources = (0..10).map(|item| folders.scratch.join("from").join(name(item)));
    let sources: Vec<_> = sources.collect();
    let sources: Vec<&std::path::Path> = sources.iter().map(std::path::PathBuf::as_path).collect();
    let (work, _noted, owner) = tests::work(tests::request(JobKind::Trash, &sources, None), None);
    let work = work.trashing_into(folders.place());
    let stop = owner.flag();
    steps::on_synced(move || stop.set());

    worker::run(&work);

    assert_eq!(names_in(&folders.scratch.join("from")).len(), 10);
    assert_eq!(folders.trashed_names("info"), 0);
}
