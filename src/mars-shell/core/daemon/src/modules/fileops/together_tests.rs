use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use jiff::Zoned;

use super::super::files::trash::steps::{self, Step};
use super::super::files::trash::{self, BatchRoom, InfoFileRoom, TrashPlace};
use super::crash_tests::names_in;
use super::job::{ClashAnswer, JobKind};
use super::tests::{self, Scratch};
use super::trash_room_tests::within_a_minute;
use super::undo::{UndoPlan, Undoable};
use super::undo_tests::{noted_trashing_into, problems, request, undoable};
use super::work::{Note, Work};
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

fn replace_all(folders: &Folders) -> Vec<Note> {
    replace_all_by(folders, unhurried)
}

fn replace_all_by(folders: &Folders, run: impl FnOnce(&Work)) -> Vec<Note> {
    let mut copy = folders.copy("top/into");
    copy.on_clash = Some(ClashAnswer::Replace);
    steps::taken();
    noted_trashing_into(Some(folders.place()), copy, None, run)
}

fn unhurried(work: &Work) {
    work.info_ahead.at_most.set(Duration::from_mins(10));
    worker::run(work);
}

#[test]
fn replacing_many_writes_their_info_files_together_before_the_old_ones_move() {
    let folders = Folders::new("replace", 300);

    let notes = replace_all(&folders);

    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(
        counted(&steps::taken()),
        [
            (Step::Synced, 128),
            (Step::Moved, 128),
            (Step::Synced, 128),
            (Step::Moved, 128),
            (Step::Synced, 44),
            (Step::Moved, 44),
        ]
    );
    assert_eq!(folders.trashed_names("info"), 300);
    assert_eq!(folders.trashed_names("files"), 300);
}

#[test]
fn replacing_many_opens_no_more_info_files_than_the_jobs_beside_it_leave_and_gives_them_back() {
    let folders = Folders::new("replace-room", 70);
    let room = InfoFileRoom::default();
    let beside = [room.for_batch_of(300), room.for_batch_of(300)];
    assert_eq!(beside.each_ref().map(BatchRoom::items), [128, 64]);
    let mut copy = folders.copy("top/into");
    copy.on_clash = Some(ClashAnswer::Replace);
    let (work, _noted, _owner) = tests::work(copy, None);
    let work = work
        .trashing_into(folders.place())
        .sharing_info_files(room.clone());
    steps::taken();

    unhurried(&work);

    assert_eq!(
        counted(&steps::taken()),
        [
            (Step::Synced, 32),
            (Step::Moved, 32),
            (Step::Synced, 32),
            (Step::Moved, 32),
            (Step::Synced, 6),
            (Step::Moved, 6),
        ]
    );
    assert_eq!(folders.trashed_names("files"), 70);
    drop(beside);
    assert_eq!(room.for_batch_of(300).items(), 128);
}

#[test]
fn when_an_info_file_cannot_be_written_none_is_left_written_ahead() {
    let folders = Folders::new("no-info", 6);
    let refusing = folders.scratch.dir("refusing");
    let info = trash::own_drive_trash(&refusing).join("info");
    fs::create_dir_all(&info).unwrap();
    fs::set_permissions(info.parent().unwrap(), fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&info, fs::Permissions::from_mode(0o500)).unwrap();
    let mut copy = folders.copy("top/into");
    copy.on_clash = Some(ClashAnswer::Replace);
    let (work, _noted, _owner) = tests::work(copy, None);
    let place = folders.place();
    let work = work.trashing_each_into(move |target| {
        if target.ends_with(name(3)) {
            TrashPlace::Drive {
                top: refusing.clone(),
            }
        } else {
            place.clone()
        }
    });
    steps::taken();

    worker::run(&work);

    let one_by_one = [(Step::Synced, 1), (Step::Moved, 1)].repeat(5);
    assert_eq!(counted(&steps::taken()), one_by_one);
    assert_eq!(folders.trashed_names("info"), 5);
    assert_eq!(folders.trashed_names("files"), 5);
}

#[test]
fn a_replace_that_may_not_fit_on_its_drive_leaves_the_last_space_to_the_files_it_copies() {
    let folders = Folders::new("nearly-full", 6);
    let drive = rustix::fs::statvfs(folders.scratch.join("top")).unwrap();
    let last = fs::File::options()
        .write(true)
        .open(folders.scratch.join("from").join(name(5)))
        .unwrap();
    last.set_len(drive.f_blocks * drive.f_frsize).unwrap();

    replace_all(&folders);

    let one_by_one = [(Step::Synced, 1), (Step::Moved, 1)].repeat(6);
    assert_eq!(counted(&steps::taken()), one_by_one);
}

#[test]
fn a_paused_replace_holds_no_info_file_goes_on_after_resume_and_stops_at_a_cancel() {
    let folders = Folders::new("replace-paused", 300);
    let mut copy = folders.copy("top/into");
    copy.on_clash = Some(ClashAnswer::Replace);
    let (work, mut noted, owner) = tests::work(copy, None);
    let work = work.trashing_into(folders.place());
    let (pause, stop) = (work.pause_gate(), owner.flag());
    let info = trash::own_drive_trash(&folders.scratch.join("top")).join("info");
    let (paused, seen) = mpsc::channel();
    let watcher = thread::spawn({
        let pause = pause.clone();
        move || {
            let only_the_moved = |moved| {
                seen.recv().unwrap();
                within_a_minute(|| fs::read_dir(&info).unwrap().count() == moved)
            };
            let first = only_the_moved(50);
            pause.resume();
            let second = only_the_moved(200);
            stop.set();
            pause.wake();
            (first, second)
        }
    });
    let mut moved = 0;
    steps::taken();
    steps::on_moved(move || {
        moved += 1;
        if moved == 50 || moved == 200 {
            pause.pause();
            paused.send(()).unwrap();
        }
    });

    unhurried(&work);
    steps::on_moved(|| {});

    assert_eq!(
        watcher.join().unwrap(),
        (true, true),
        "a paused Replace held info files"
    );
    assert_eq!(
        counted(&steps::taken()),
        [
            (Step::Synced, 128),
            (Step::Moved, 50),
            (Step::Synced, 128),
            (Step::Moved, 128),
            (Step::Synced, 122),
            (Step::Moved, 22),
        ]
    );
    let mut notes = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        notes.push(note);
    }
    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(folders.trashed_names("files"), 200);
    assert_eq!(folders.trashed_names("info"), 200);
}

#[test]
fn a_cancel_while_a_replace_writes_ahead_keeps_to_the_file_under_way() {
    let folders = Folders::new("replace-held", 300);
    let mut copy = folders.copy("top/into");
    copy.on_clash = Some(ClashAnswer::Replace);
    let (work, _noted, owner) = tests::work(copy, None);
    let (stop, place) = (owner.flag(), folders.place());
    let looked_at = Arc::new(AtomicUsize::new(0));
    let looking = Arc::clone(&looked_at);
    let work = work.trashing_each_into(move |_| {
        if looking.fetch_add(1, Ordering::SeqCst) == 10 {
            stop.set();
        }
        place.clone()
    });
    steps::taken();

    unhurried(&work);

    assert_eq!(
        counted(&steps::taken()),
        [(Step::Synced, 1), (Step::Moved, 1)]
    );
    assert_eq!(looked_at.load(Ordering::SeqCst), 11);
    assert_eq!(folders.trashed_names("files"), 1);
    assert_eq!(folders.trashed_names("info"), 1);
}

#[test]
fn an_info_file_written_ahead_for_a_replace_that_never_happens_is_removed() {
    let folders = Folders::new("never", 4);
    let gone = folders.scratch.join("from").join(name(2));
    steps::on_synced(move || {
        fs::remove_file(&gone).ok();
    });

    let notes = replace_all(&folders);

    assert_eq!(problems(&notes).len(), 1);
    assert_eq!(
        fs::read(folders.scratch.join("top/into").join(name(2))).unwrap(),
        b"old"
    );
    assert_eq!(folders.trashed_names("info"), 3);
    assert_eq!(folders.trashed_names("files"), 3);
}

#[test]
fn one_written_ahead_in_vain_is_gone_once_the_next_batch_is_written() {
    let folders = Folders::new("in-vain", 200);
    let gone = folders.scratch.join("from").join(name(2));
    let info = trash::own_drive_trash(&folders.scratch.join("top"))
        .join("info")
        .join(format!("{}.trashinfo", name(2)));
    let in_vain = Arc::new(Mutex::new(Vec::new()));
    let (seen, mut moved) = (Arc::clone(&in_vain), 0);
    steps::on_moved(move || {
        fs::remove_file(&gone).ok();
        moved += 1;
        if moved == 100 || moved == 150 {
            seen.lock().unwrap().push(info.exists());
        }
    });

    let notes = replace_all(&folders);
    steps::on_moved(|| {});

    assert_eq!(problems(&notes).len(), 1);
    assert_eq!(*in_vain.lock().unwrap(), [true, false]);
    assert_eq!(folders.trashed_names("files"), 199);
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

#[test]
fn a_replace_held_up_past_the_limit_dates_the_next_old_file_when_it_moves() {
    let folders = Folders::new("replace-held-up", 3);
    let resumed = Arc::new(OnceLock::new());
    let after_the_first = Arc::clone(&resumed);
    steps::on_moved(move || {
        if after_the_first.get().is_none() {
            thread::sleep(Duration::from_secs(3));
            after_the_first.set(Zoned::now()).ok();
        }
    });

    let notes = replace_all_by(&folders, worker::run);
    steps::on_moved(|| {});

    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    let resumed = resumed.get().expect("the first old file moved");
    let resumed = resumed.strftime("%Y-%m-%dT%H:%M:%S").to_string();
    let info = trash::own_drive_trash(&folders.scratch.join("top")).join("info");
    for item in 1..folders.items {
        let text = fs::read_to_string(info.join(format!("{}.trashinfo", name(item)))).unwrap();
        let deleted = text.split("DeletionDate=").nth(1).unwrap().trim_end();
        assert!(deleted >= resumed.as_str(), "{deleted} before {resumed}");
    }
    assert_eq!(folders.trashed_names("info"), 3);
    assert_eq!(folders.trashed_names("files"), 3);
}
