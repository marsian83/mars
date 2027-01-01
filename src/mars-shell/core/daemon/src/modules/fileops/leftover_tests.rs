use std::ffi::OsStr;
use std::fs::{self, FileTimes};
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use super::copied::{Copied, Leftover, Lookup, Matching, Source};
use super::fat::Fat;
use super::job::{ClashAnswer, ItemError, JobId, JobKind, ProblemCode};
use super::journal::{self, Journal};
use super::manifest::{Manifest, Room};
use super::mounts::MountKind;
use super::tests::{Scratch, ended, problems, request, run, work};
use super::tree_copy::{Building, Copier, Landing};
use super::tree_move;
use super::walking::Folder;
use super::work::{Controls, End, Note, Work};
use crate::util::fingerprint::Fingerprint;
use crate::util::jobs::{PauseGate, StopOnDrop};

const PAST_THE_LARGEST_EXT4_FILE: u64 = 17 << 40;

fn other_device_than(scratch: &Scratch, name: &str) -> Option<Scratch> {
    let other_device = Path::new("/dev/shm");
    let shm = fs::metadata(other_device).ok()?;
    let ours = fs::metadata(&scratch.0).unwrap().dev();
    (shm.dev() != ours).then(|| Scratch::under(other_device, name))
}

fn left_in_both(notes: &[Note]) -> Vec<PathBuf> {
    notes
        .iter()
        .filter_map(|note| match note {
            Note::LeftInBoth(path) => Some(path.clone()),
            _ => None,
        })
        .collect()
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_move_across_devices_removes_only_what_it_copied() {
    for matching in [Matching::ByIdentity, Matching::ByPlace] {
        for lookup in [Lookup::Cached, Lookup::FromTheSource] {
            removes_only_what_it_copied(Source { matching, lookup });
        }
    }
}

fn cached(matching: Matching) -> Source {
    Source {
        matching,
        lookup: Lookup::Cached,
    }
}

fn removes_only_what_it_copied(source_kind: Source) {
    let scratch = Scratch::new("leftover-arrivals");
    let source = scratch.dir("from/Trip");
    fs::write(source.join("a.jpg"), "a").unwrap();
    fs::write(source.join("edited.txt"), "first").unwrap();
    fs::write(scratch.dir("from/Trip/Day 1").join("b.jpg"), "b").unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Move, &[&source], Some(&into)), None);
    let from = Folder::open(&scratch.0.join("from")).unwrap();
    let copied = copy_recorded(&work, &from, "Trip", &into, source_kind);

    fs::write(source.join("Day 1/arrived.jpg"), "new").unwrap();
    fs::create_dir(source.join("Made meanwhile")).unwrap();
    let mut edited = fs::OpenOptions::new()
        .append(true)
        .open(source.join("edited.txt"))
        .unwrap();
    edited.write_all(b" and more").unwrap();
    drop(edited);

    let leftover = copied.remove_from(&from, OsStr::new("Trip"), &work);

    assert_eq!(leftover.unwrap(), Leftover::Stayed);
    assert_eq!(names_in(&source), ["Day 1", "Made meanwhile", "edited.txt"]);
    assert_eq!(names_in(&source.join("Day 1")), ["arrived.jpg"]);
    assert_eq!(
        fs::read_to_string(source.join("edited.txt")).unwrap(),
        "first and more"
    );
    assert_eq!(
        names_in(&into.join("Trip")),
        ["Day 1", "a.jpg", "edited.txt"]
    );
}

#[test]
fn a_skipped_clash_inside_a_move_across_devices_keeps_only_that_file() {
    let scratch = Scratch::new("leftover-skip");
    let Some(far) = other_device_than(&scratch, "leftover-skip-far") else {
        return;
    };
    let source = scratch.dir("Trip");
    fs::write(source.join("a.jpg"), "a").unwrap();
    fs::write(source.join("b.jpg"), "new b").unwrap();
    fs::create_dir(far.0.join("Trip")).unwrap();
    fs::write(far.0.join("Trip/b.jpg"), "old b").unwrap();

    let notes = run(
        request(JobKind::Move, &[&source], Some(&far.0)),
        Some(ClashAnswer::Skip),
    );

    assert_eq!(ended(&notes), End::Done, "{notes:?}");
    assert!(problems(&notes).is_empty(), "{notes:?}");
    assert_eq!(names_in(&source), ["b.jpg"]);
    assert_eq!(fs::read_to_string(source.join("b.jpg")).unwrap(), "new b");
    assert_eq!(fs::read_to_string(far.0.join("Trip/a.jpg")).unwrap(), "a");
    assert_eq!(
        fs::read_to_string(far.0.join("Trip/b.jpg")).unwrap(),
        "old b"
    );
    assert_eq!(left_in_both(&notes), [source]);
}

#[test]
fn a_move_across_devices_that_skips_a_whole_file_leaves_no_row_behind() {
    let scratch = Scratch::new("leftover-skip-file");
    let Some(far) = other_device_than(&scratch, "leftover-skip-file-far") else {
        return;
    };
    let source = scratch.dir("from").join("b.jpg");
    fs::write(&source, "new b").unwrap();
    fs::write(far.0.join("b.jpg"), "old b").unwrap();

    let notes = run(
        request(JobKind::Move, &[&source], Some(&far.0)),
        Some(ClashAnswer::Skip),
    );

    assert_eq!(ended(&notes), End::Done, "{notes:?}");
    assert_eq!(fs::read_to_string(&source).unwrap(), "new b");
    assert_eq!(fs::read_to_string(far.0.join("b.jpg")).unwrap(), "old b");
    assert!(left_in_both(&notes).is_empty(), "{notes:?}");
}

#[test]
fn a_file_that_fails_mid_copy_leaves_nothing_under_any_name() {
    let scratch = Scratch::new("leftover-half-written");
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Copy, &[], Some(&into)), None);
    let mut copier = Copier::new(&work, MountKind::Local);
    let process = Folder::open(Path::new(&format!("/proc/{}", std::process::id()))).unwrap();
    let target = Folder::open(&into).unwrap();
    for building in [Building::Fresh, Building::Shared] {
        let copied = copier.copy_entry(
            &process,
            OsStr::new("mem"),
            Landing::new(&target, building, None),
        );
        assert!(
            matches!(
                copied,
                Err(ItemError::Problem {
                    code: ProblemCode::Failed,
                    ..
                })
            ),
            "unreadable memory fails the file: {copied:?}"
        );
        assert!(names_in(&into).is_empty(), "{building:?}");
    }
}

fn copy_recorded(work: &Work, from: &Folder, name: &str, into: &Path, source: Source) -> Copied {
    let target = Folder::open(into).unwrap();
    let mut copier = Copier::new(work, MountKind::Local);
    copier.copied = Some(Copied::new(source, &from.path_of(OsStr::new(name)), 0));
    copier
        .copy_entry(
            from,
            OsStr::new(name),
            Landing::new(&target, Building::Shared, None),
        )
        .unwrap();
    copier.copied.take().unwrap()
}

#[test]
fn a_moved_file_saved_over_during_the_copy_stays_in_the_source() {
    let scratch = Scratch::new("leftover-saved-over");
    let from = scratch.dir("from");
    fs::write(from.join("report.odt"), "old").unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Move, &[], Some(&into)), None);
    let folder = Folder::open(&from).unwrap();
    let copied = copy_recorded(
        &work,
        &folder,
        "report.odt",
        &into,
        cached(Matching::ByIdentity),
    );
    fs::write(from.join("report.odt.saving"), "new").unwrap();
    fs::rename(from.join("report.odt.saving"), from.join("report.odt")).unwrap();

    let leftover = copied.remove_from(&folder, OsStr::new("report.odt"), &work);

    assert_eq!(leftover.unwrap(), Leftover::Stayed);
    assert_eq!(fs::read_to_string(from.join("report.odt")).unwrap(), "new");
    assert_eq!(fs::read_to_string(into.join("report.odt")).unwrap(), "old");
}

#[test]
fn a_same_size_edit_whose_time_was_set_back_stays_in_the_source() {
    let scratch = Scratch::new("leftover-time-set-back");
    let from = scratch.dir("from");
    let notes = from.join("notes.txt");
    fs::write(&notes, "first").unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Move, &[], Some(&into)), None);
    let folder = Folder::open(&from).unwrap();
    let copied = copy_recorded(
        &work,
        &folder,
        "notes.txt",
        &into,
        cached(Matching::ByIdentity),
    );
    let modified = fs::metadata(&notes).unwrap().modified().unwrap();
    fs::write(&notes, "fixed").unwrap();
    fs::File::options()
        .write(true)
        .open(&notes)
        .unwrap()
        .set_times(FileTimes::new().set_modified(modified))
        .unwrap();

    let leftover = copied.remove_from(&folder, OsStr::new("notes.txt"), &work);

    assert_eq!(leftover.unwrap(), Leftover::Stayed);
    assert_eq!(fs::read_to_string(&notes).unwrap(), "fixed");
}

#[test]
fn a_same_size_edit_of_a_hard_linked_file_whose_time_was_set_back_stays_in_the_source() {
    let scratch = Scratch::new("leftover-linked-time-set-back");
    let source = scratch.dir("from/Trip");
    let notes = source.join("a.txt");
    fs::write(&notes, "first").unwrap();
    fs::hard_link(&notes, source.join("b.txt")).unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Move, &[], Some(&into)), None);
    let from = Folder::open(&scratch.0.join("from")).unwrap();
    let copied = copy_recorded(&work, &from, "Trip", &into, cached(Matching::ByIdentity));
    let modified = fs::metadata(&notes).unwrap().modified().unwrap();
    fs::write(&notes, "fixed").unwrap();
    fs::File::options()
        .write(true)
        .open(&notes)
        .unwrap()
        .set_times(FileTimes::new().set_modified(modified))
        .unwrap();

    let leftover = copied.remove_from(&from, OsStr::new("Trip"), &work);

    assert_eq!(leftover.unwrap(), Leftover::Stayed);
    assert_eq!(names_in(&source), ["a.txt", "b.txt"]);
    assert_eq!(fs::read_to_string(source.join("b.txt")).unwrap(), "fixed");
}

#[test]
fn a_skipped_hard_link_keeps_every_name_of_its_file_in_the_source() {
    let scratch = Scratch::new("leftover-hard-link");
    let Some(far) = other_device_than(&scratch, "leftover-hard-link-far") else {
        return;
    };
    let source = scratch.dir("Trip");
    fs::write(source.join("a.jpg"), "a").unwrap();
    fs::hard_link(source.join("a.jpg"), source.join("b.jpg")).unwrap();
    fs::create_dir(far.0.join("Trip")).unwrap();
    fs::write(far.0.join("Trip/a.jpg"), "old a").unwrap();

    let notes = run(
        request(JobKind::Move, &[&source], Some(&far.0)),
        Some(ClashAnswer::Skip),
    );

    assert_eq!(ended(&notes), End::Done, "{notes:?}");
    assert_eq!(names_in(&source), ["a.jpg", "b.jpg"]);
    assert_eq!(
        fs::read_to_string(far.0.join("Trip/a.jpg")).unwrap(),
        "old a"
    );
    assert_eq!(left_in_both(&notes), [source]);
}

#[test]
fn a_move_onto_another_name_of_the_same_file_says_both_stay() {
    let scratch = Scratch::new("leftover-same-file");
    let (from, into) = (scratch.dir("from"), scratch.dir("to"));
    let source = from.join("x.txt");
    fs::write(&source, "x").unwrap();
    fs::hard_link(&source, into.join("x.txt")).unwrap();

    let notes = run(request(JobKind::Move, &[&source], Some(&into)), None);

    assert_eq!(ended(&notes), End::Done, "{notes:?}");
    assert_eq!(left_in_both(&notes), std::slice::from_ref(&source));
    assert!(source.exists() && into.join("x.txt").exists());

    let onto_itself = run(request(JobKind::Move, &[&source], Some(&from)), None);
    assert!(left_in_both(&onto_itself).is_empty(), "{onto_itself:?}");
    assert!(source.exists());
}

fn limits_file_size(scratch: &Scratch) -> bool {
    let probe = fs::File::create(scratch.0.join("probe")).unwrap();
    let refused = probe.write_at(b"x", PAST_THE_LARGEST_EXT4_FILE).is_err();
    fs::remove_file(scratch.0.join("probe")).unwrap();
    refused
}

fn copy_paused(pause: PauseGate, source: &Path, into: &Path) -> Vec<Note> {
    let (notes, mut noted) = tokio::sync::mpsc::unbounded_channel();
    let (_answers, answered) = mpsc::channel();
    let owner = StopOnDrop::default();
    let controls = Controls {
        stop: owner.flag(),
        pause,
        answers: answered,
        notes,
    };
    let request = request(JobKind::Copy, &[source], Some(into));
    let work = Work::new(JobId(1), request, Arc::default(), controls);
    let (parent, name) = Folder::holding(source).unwrap();
    let target = Folder::open(into).unwrap();
    let mut copier = Copier::new(&work, MountKind::Local);
    copier
        .copy_item(
            &parent,
            &name,
            Landing::new(&target, Building::Shared, None),
        )
        .unwrap();
    let mut seen = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        seen.push(note);
    }
    seen
}

struct ResumeOnDrop(PauseGate);

impl Drop for ResumeOnDrop {
    fn drop(&mut self) {
        self.0.resume();
    }
}

fn folder_being_written(into: &Path, file: &str) -> PathBuf {
    for _ in 0..1000 {
        let found = fs::read_dir(into)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|folder| folder.join(file).exists());
        if let Some(folder) = found {
            return folder;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{file} never started copying into {}", into.display());
}

#[test]
fn a_folder_holding_an_unfinished_file_that_cannot_be_removed_never_lands() {
    let scratch = Scratch::new("leftover-stuck-unfinished");
    let Some(far) = other_device_than(&scratch, "leftover-stuck-unfinished-far") else {
        return;
    };
    if !limits_file_size(&scratch) {
        return;
    }
    let source = far.dir("Dump");
    let mut huge = fs::File::create(source.join("huge.img")).unwrap();
    huge.seek(SeekFrom::Start(PAST_THE_LARGEST_EXT4_FILE))
        .unwrap();
    huge.write_all(b"x").unwrap();
    drop(huge);
    let into = scratch.dir("to");
    let pause = PauseGate::default();
    pause.pause();

    let notes = std::thread::scope(|scope| {
        let copying = scope.spawn(|| copy_paused(pause.clone(), &source, &into));
        let resuming = ResumeOnDrop(pause.clone());
        let made = folder_being_written(&into, "huge.img");
        fs::set_permissions(&made, fs::Permissions::from_mode(0o500)).unwrap();
        drop(resuming);
        copying.join().unwrap()
    });

    assert!(!into.join("Dump").exists(), "{notes:?}");
    assert!(problems(&notes).contains(&ProblemCode::Failed), "{notes:?}");
}

fn renumber(file: &Path) {
    let modified = fs::metadata(file).unwrap().modified().unwrap();
    let renumbered = file.with_extension("renumbered");
    fs::copy(file, &renumbered).unwrap();
    fs::File::options()
        .write(true)
        .open(&renumbered)
        .unwrap()
        .set_times(FileTimes::new().set_modified(modified))
        .unwrap();
    fs::rename(&renumbered, file).unwrap();
}

#[test]
fn a_renumbered_file_counts_as_copied_only_when_entries_match_by_place() {
    for (matching, left) in [
        (Matching::ByPlace, Leftover::Gone),
        (Matching::ByIdentity, Leftover::Stayed),
    ] {
        let scratch = Scratch::new("leftover-renumbered");
        let photo = scratch.dir("from/Trip/Day 1").join("a.jpg");
        fs::write(&photo, "a").unwrap();
        let into = scratch.dir("to");
        let (work, _noted, _owner) = work(request(JobKind::Move, &[], Some(&into)), None);
        let from = Folder::open(&scratch.0.join("from")).unwrap();
        let copied = copy_recorded(&work, &from, "Trip", &into, cached(matching));
        renumber(&photo);

        let leftover = copied.remove_from(&from, OsStr::new("Trip"), &work);

        assert_eq!(leftover.unwrap(), left, "{matching:?}");
        assert_eq!(photo.exists(), left == Leftover::Stayed, "{matching:?}");
        assert_eq!(
            fs::read_to_string(into.join("Trip/Day 1/a.jpg")).unwrap(),
            "a"
        );
    }
}

#[test]
fn every_name_of_a_hard_linked_file_leaves_the_source_once_copied() {
    for matching in [Matching::ByIdentity, Matching::ByPlace] {
        every_name_leaves(matching);
    }
}

fn every_name_leaves(matching: Matching) {
    let scratch = Scratch::new("leftover-two-names");
    let source = scratch.dir("from/Trip");
    fs::write(source.join("a.bin"), "same bytes").unwrap();
    fs::hard_link(source.join("a.bin"), source.join("b.bin")).unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Move, &[], Some(&into)), None);
    let from = Folder::open(&scratch.0.join("from")).unwrap();
    let copied = copy_recorded(&work, &from, "Trip", &into, cached(matching));

    let leftover = copied.remove_from(&from, OsStr::new("Trip"), &work);

    assert_eq!(leftover.unwrap(), Leftover::Gone, "{matching:?}");
    assert!(!source.exists());
    assert_eq!(names_in(&into.join("Trip")), ["a.bin", "b.bin"]);
}

#[test]
fn a_folder_that_could_not_be_listed_leaves_no_empty_copy_in_its_parent() {
    let scratch = Scratch::new("leftover-unlisted");
    let source = scratch.dir("from/Dump");
    fs::write(source.join("a.txt"), "a").unwrap();
    let locked = scratch.dir("from/Dump/Outer/Locked");
    fs::write(locked.join("x.txt"), "x").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o400)).unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Copy, &[], Some(&into)), None);
    let mut copier = Copier::new(&work, MountKind::Local);
    let from = Folder::open(&scratch.0.join("from")).unwrap();
    let target = Folder::open(&into).unwrap();

    let copied = copier.copy_entry(
        &from,
        OsStr::new("Dump"),
        Landing::new(&target, Building::Shared, None),
    );
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();

    assert!(copied.is_ok(), "{copied:?}");
    assert_eq!(names_in(&into.join("Dump")), ["Outer", "a.txt"]);
    assert!(names_in(&into.join("Dump/Outer")).is_empty());
}

#[test]
fn a_moved_file_whose_private_removal_name_is_taken_stays_in_the_source() {
    let scratch = Scratch::new("leftover-aside-taken");
    let from = scratch.dir("from");
    fs::write(from.join("a.txt"), "a").unwrap();
    fs::write(from.join(".a.txt.mars-swap-1"), "someone's").unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Move, &[], Some(&into)), None);
    let folder = Folder::open(&from).unwrap();
    let copied = copy_recorded(&work, &folder, "a.txt", &into, cached(Matching::ByIdentity));

    let leftover = copied.remove_from(&folder, OsStr::new("a.txt"), &work);

    assert_eq!(leftover.unwrap(), Leftover::Stayed);
    assert_eq!(names_in(&from), [".a.txt.mars-swap-1", "a.txt"]);
    assert_eq!(
        fs::read_to_string(from.join(".a.txt.mars-swap-1")).unwrap(),
        "someone's"
    );
}

#[test]
fn a_moved_folder_leaves_no_private_removal_names_behind() {
    let scratch = Scratch::new("leftover-aside-clean");
    let source = scratch.dir("from/Trip");
    fs::write(source.join("a.jpg"), "a").unwrap();
    fs::write(scratch.dir("from/Trip/Day 1").join("b.jpg"), "b").unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Move, &[&source], Some(&into)), None);
    let from = Folder::open(&scratch.0.join("from")).unwrap();
    let copied = copy_recorded(&work, &from, "Trip", &into, cached(Matching::ByIdentity));

    let leftover = copied.remove_from(&from, OsStr::new("Trip"), &work);

    assert_eq!(leftover.unwrap(), Leftover::Gone);
    assert!(names_in(&scratch.0.join("from")).is_empty());
    assert_eq!(names_in(&into.join("Trip")), ["Day 1", "a.jpg"]);
}

#[test]
fn a_move_across_devices_of_a_file_too_big_for_the_drive_is_not_left_in_both() {
    let scratch = Scratch::new("leftover-too-big");
    let Some(far) = other_device_than(&scratch, "leftover-too-big-far") else {
        return;
    };
    let from = scratch.dir("from");
    fs::File::create(from.join("disk.img"))
        .unwrap()
        .set_len(5 << 30)
        .unwrap();
    let (notes, mut noted) = tokio::sync::mpsc::unbounded_channel();
    let (_answers, answered) = mpsc::channel();
    let owner = StopOnDrop::default();
    let controls = Controls {
        stop: owner.flag(),
        pause: PauseGate::default(),
        answers: answered,
        notes,
    };
    let request = request(JobKind::Move, &[&from.join("disk.img")], Some(&far.0));
    let work = Work::new(JobId(1), request, Arc::default(), controls);
    let mut copier = Copier::new(&work, MountKind::Local);
    copier.fat = Some(Fat::Fat32);
    let into = Folder::open(&far.0).unwrap();

    tree_move::move_item(
        &mut copier,
        &Folder::open(&from).unwrap(),
        OsStr::new("disk.img"),
        &into,
    )
    .unwrap();

    let mut seen = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        seen.push(note);
    }
    assert_eq!(problems(&seen), [ProblemCode::TooBig], "{seen:?}");
    assert!(left_in_both(&seen).is_empty(), "{seen:?}");
    assert_eq!(names_in(&from), ["disk.img"]);
    assert!(names_in(&far.0).is_empty());
}

#[test]
fn a_moved_file_with_a_name_near_the_limit_leaves_the_source() {
    let scratch = Scratch::new("leftover-aside-long");
    let from = scratch.dir("from");
    let name = format!("{}.txt", "é".repeat(124));
    fs::write(from.join(&name), "a").unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Move, &[], Some(&into)), None);
    let folder = Folder::open(&from).unwrap();
    let copied = copy_recorded(&work, &folder, &name, &into, cached(Matching::ByIdentity));

    let leftover = copied.remove_from(&folder, OsStr::new(&name), &work);

    assert_eq!(leftover.unwrap(), Leftover::Gone);
    assert!(names_in(&from).is_empty(), "{:?}", names_in(&from));
}

#[test]
fn the_removal_pass_journals_the_source_folder_before_it_sets_a_file_aside() {
    let scratch = Scratch::new("leftover-aside-journaled");
    let journals = scratch.dir("journal");
    let from = scratch.dir("from");
    fs::write(from.join("a.txt"), "a").unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Move, &[], Some(&into)), None);
    let work = work.for_job(Some((journals.clone(), 1.0)), None);
    work.begin_journal();
    let folder = Folder::open(&from).unwrap();
    let copied = copy_recorded(&work, &folder, "a.txt", &into, cached(Matching::ByIdentity));

    copied
        .remove_from(&folder, OsStr::new("a.txt"), &work)
        .unwrap();

    let lines = fs::read_to_string(journals.join("1.move.jsonl")).unwrap();
    let wanted = serde_json::json!({ "temp_folder": from }).to_string();
    assert!(lines.lines().any(|line| line == wanted), "{lines}");
}

fn cut_off_move_with_an_aside(scratch: &Scratch, taken: bool) -> (PathBuf, Vec<ProblemCode>) {
    let journals = scratch.dir("journal");
    let from = scratch.dir("from");
    fs::write(from.join(".a.txt.mars-swap-7"), "mine").unwrap();
    if taken {
        fs::write(from.join("a.txt"), "someone's").unwrap();
    }
    let into = scratch.dir("to");
    let moved = request(JobKind::Move, &[&from.join("a.txt")], Some(&into));
    let mut journal = Journal::begin(&journals, JobId(7), &moved, 1.0).unwrap();
    journal.aside_folder(&from).unwrap();

    let cut = journal::cut_off_jobs(&journals);

    let codes = cut[0].problems.iter().map(|problem| problem.code).collect();
    (from, codes)
}

#[test]
fn a_move_cut_off_while_a_file_sat_under_its_private_name_gets_it_back_at_start() {
    let scratch = Scratch::new("leftover-aside-swept");

    let (from, codes) = cut_off_move_with_an_aside(&scratch, false);

    assert_eq!(names_in(&from), ["a.txt"]);
    assert_eq!(fs::read_to_string(from.join("a.txt")).unwrap(), "mine");
    assert_eq!(codes, [ProblemCode::CutOff]);
}

#[test]
fn a_cut_off_move_whose_name_was_taken_since_keeps_both_at_start() {
    let scratch = Scratch::new("leftover-aside-swept-taken");

    let (from, codes) = cut_off_move_with_an_aside(&scratch, true);

    assert_eq!(names_in(&from), ["a 2.txt", "a.txt"]);
    assert_eq!(fs::read_to_string(from.join("a 2.txt")).unwrap(), "mine");
    assert_eq!(fs::read_to_string(from.join("a.txt")).unwrap(), "someone's");
    assert_eq!(codes, [ProblemCode::KeptBoth, ProblemCode::CutOff]);
}

#[test]
fn a_landed_folder_is_listed_under_its_temp_name_so_a_later_arrival_is_not_counted_as_made() {
    let scratch = Scratch::new("listed-before-landing");
    let into = scratch.dir("to");
    fs::create_dir_all(into.join(".temp/inside")).unwrap();
    fs::write(into.join(".temp/inside/made.txt"), "made").unwrap();
    let (work, _noted, _owner) = work(request(JobKind::Copy, &[], Some(&into)), None);
    let mut copier = Copier::new(&work, MountKind::Local);
    copier.listing_room = Some(Room::FULL);
    let target = Folder::open(&into).unwrap();

    let listing = copier.listed_before_landing(&target, OsStr::new(".temp"));
    fs::rename(into.join(".temp"), into.join("Project")).unwrap();
    fs::write(into.join("Project/inside/arrived.txt"), "theirs").unwrap();
    copier.note_landed(
        &target,
        OsStr::new("Project"),
        OsStr::new("Project"),
        listing,
    );

    let landed = &copier.landed[0];
    let made = Manifest::of_item(landed.print, &landed.contents).unwrap();
    let print_of = |inner: &str| Fingerprint::read(&into.join("Project").join(inner)).unwrap();
    assert!(made.still_as_made(Path::new("inside/made.txt"), &print_of("inside/made.txt")));
    assert!(!made.still_as_made(
        Path::new("inside/arrived.txt"),
        &print_of("inside/arrived.txt")
    ));
}
