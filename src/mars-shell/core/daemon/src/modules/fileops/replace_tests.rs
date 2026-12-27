use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;

use super::super::files::trash::{self, Mount, MountTable, TrashPlace};
use super::job::{Answer, ClashAnswer, JobId, JobKind, ProblemCode, Request};
use super::journal::{self, Journal};
use super::mounts::MountKind;
use super::placing::{Placer, Swapped, Way};
use super::tests::{Scratch, problems, request, run, run_asked, work};
use super::walking::Folder;
use super::work::{Note, Work};
use super::worker;

pub(super) struct Elsewhere {
    pub scratch: Scratch,
    pub folder: PathBuf,
    _far: Scratch,
}

pub(super) fn elsewhere(name: &str) -> Option<Elsewhere> {
    let other_device = Path::new("/dev/shm");
    let scratch = Scratch::new(name);
    let shm = fs::metadata(other_device).ok()?;
    if shm.dev() == fs::metadata(&scratch.0).unwrap().dev() {
        return None;
    }
    let far = Scratch::under(other_device, name);
    let folder = scratch.0.join("through-a-link");
    symlink(&far.0, &folder).unwrap();
    Some(Elsewhere {
        scratch,
        folder,
        _far: far,
    })
}

pub(super) fn unplugged(scratch: &Scratch) -> TrashPlace {
    TrashPlace::Drive {
        top: scratch.0.join("unplugged-drive"),
    }
}

pub(super) fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn received(noted: &mut UnboundedReceiver<(JobId, Note)>) -> Vec<Note> {
    let mut notes = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        notes.push(note);
    }
    notes
}

fn run_trashing_into(request: Request, answer: ClashAnswer, place: TrashPlace) -> Vec<Note> {
    let (work, mut noted, _owner) = work(request, Some(Answer::All(answer)));
    worker::run(&work.trashing_into(place));
    received(&mut noted)
}

struct Clash {
    scratch: Scratch,
    staging: PathBuf,
    into: PathBuf,
}

fn clash(name: &str) -> Clash {
    let scratch = Scratch::new(name);
    let staging = scratch.dir("into/.staging");
    let into = scratch.0.join("into");
    fs::write(staging.join("a.txt"), "new").unwrap();
    fs::write(into.join("a.txt"), "old").unwrap();
    Clash {
        scratch,
        staging,
        into,
    }
}

fn replaced_without_exchange(clash: &Clash, place: TrashPlace) -> (Swapped, Vec<Note>) {
    let (work, mut noted, _owner) = work(request(JobKind::Copy, &[], None), None);
    let swapped = replaced_in(&work.trashing_into(place), clash);
    (swapped, received(&mut noted))
}

struct Journaled {
    swapped: Swapped,
    mark_at_trash_step: Value,
    mark_after: Value,
}

fn journaled_replace_without_exchange(clash: &Clash, place: TrashPlace) -> Journaled {
    let journals = clash.scratch.dir("journal");
    let at_trash_step = Arc::new(Mutex::new(Value::Null));
    let (work, _noted, _owner) = work(request(JobKind::Copy, &[], None), None);
    let work = work
        .trashing_into(place)
        .for_job(Some((journals.clone(), 1.0)), None)
        .calling_at_trash_step({
            let seen = Arc::clone(&at_trash_step);
            let journals = journals.clone();
            move || *seen.lock().unwrap() = replacing_mark_in(&journals)
        });
    work.begin_journal();
    let swapped = replaced_in(&work, clash);
    Journaled {
        swapped,
        mark_at_trash_step: at_trash_step.lock().unwrap().take(),
        mark_after: replacing_mark_in(&journals),
    }
}

fn replacing_mark_in(journals: &Path) -> Value {
    let lines = fs::read(journals.join("1.copy.jsonl")).unwrap();
    lines
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice::<Value>(line).unwrap())
        .fold(Value::Null, |mark, line| match line {
            Value::Object(mut fields) if fields.contains_key("replacing") => {
                fields.remove("replacing").unwrap_or(Value::Null)
            }
            Value::String(word) if word == "replaced" => Value::Null,
            _ => mark,
        })
}

fn replaced_in(work: &Work, clash: &Clash) -> Swapped {
    let from = Folder::open(&clash.staging).unwrap();
    let into = Folder::open(&clash.into).unwrap();
    let placer = Placer::new(JobId(1), MountKind::Fuse);
    let name = OsStr::new("a.txt");
    let way = Way {
        from: &from,
        name,
        into: &into,
        target: name,
    };
    placer.replaced_without_exchange(work, way).unwrap()
}

fn drive_trash_of(clash: &Clash) -> TrashPlace {
    TrashPlace::Drive {
        top: clash.scratch.0.clone(),
    }
}

#[test]
fn a_copy_whose_replaced_file_the_trash_refuses_keeps_the_old_file() {
    let scratch = Scratch::new("replace-copy");
    let disk = scratch.dir("disk");
    let into = scratch.dir("into");
    fs::write(disk.join("a.txt"), "new").unwrap();
    fs::write(into.join("a.txt"), "old").unwrap();

    let notes = run_trashing_into(
        request(JobKind::Copy, &[&disk.join("a.txt")], Some(&into)),
        ClashAnswer::Replace,
        unplugged(&scratch),
    );

    assert_eq!(problems(&notes), [ProblemCode::NotReplaced], "{notes:?}");
    assert_eq!(fs::read_to_string(into.join("a.txt")).unwrap(), "old");
    assert_eq!(names_in(&into), ["a.txt"]);
}

#[test]
fn a_move_whose_replaced_file_the_trash_refuses_leaves_both_where_they_were() {
    let scratch = Scratch::new("replace-move");
    let from = scratch.dir("from");
    let into = scratch.dir("into");
    fs::write(from.join("a.txt"), "new").unwrap();
    fs::write(into.join("a.txt"), "old").unwrap();

    let notes = run_trashing_into(
        request(JobKind::Move, &[&from.join("a.txt")], Some(&into)),
        ClashAnswer::Replace,
        unplugged(&scratch),
    );

    assert_eq!(problems(&notes), [ProblemCode::NotReplaced], "{notes:?}");
    assert_eq!(fs::read_to_string(into.join("a.txt")).unwrap(), "old");
    assert_eq!(fs::read_to_string(from.join("a.txt")).unwrap(), "new");
}

#[test]
fn an_old_file_that_cant_swap_back_stays_in_the_target_folder_not_in_staging() {
    let clash = clash("replace-swap-back");
    let from = Folder::open(&clash.staging).unwrap();
    let into = Folder::open(&clash.into).unwrap();
    let placer = Placer::new(JobId(1), MountKind::Local);
    let (work, mut noted, _owner) = work(request(JobKind::Copy, &[], None), None);
    let work = work.trashing_into(unplugged(&clash.scratch));
    let name = OsStr::new("a.txt");
    let way = Way {
        from: &from,
        name,
        into: &into,
        target: name,
    };
    let Ok(swap) = placer.swapped(&work, way) else {
        panic!("the swap didn't start");
    };
    fs::rename(clash.into.join("a.txt"), clash.into.join("moved.txt")).unwrap();

    let swapped = swap.settled();

    assert!(matches!(swapped, Swapped::NotReplaced), "{swapped:?}");
    assert_eq!(fs::read_to_string(clash.into.join("a.txt")).unwrap(), "old");
    assert_eq!(
        fs::read_to_string(clash.into.join("moved.txt")).unwrap(),
        "new"
    );
    assert!(names_in(&clash.staging).is_empty());
    let notes = received(&mut noted);
    assert_eq!(problems(&notes), [ProblemCode::NotReplaced], "{notes:?}");
}

#[test]
fn without_exchange_the_old_file_goes_to_the_trash_before_the_new_one_takes_its_name() {
    let clash = clash("replace-no-exchange");
    let (swapped, notes) = replaced_without_exchange(&clash, drive_trash_of(&clash));

    let Swapped::Trashed(old) = swapped else {
        panic!("not trashed: {swapped:?}");
    };
    assert!(problems(&notes).is_empty(), "{notes:?}");
    assert_eq!(fs::read_to_string(clash.into.join("a.txt")).unwrap(), "new");
    assert_eq!(old.trash, trash::own_drive_trash(&clash.scratch.0));
    let in_trash = old.trash.join("files").join(&old.name);
    assert_eq!(fs::read_to_string(in_trash).unwrap(), "old");
    assert!(names_in(&clash.staging).is_empty());
}

#[test]
fn without_exchange_a_trash_that_refuses_leaves_both_where_they_were() {
    let clash = clash("replace-no-exchange-refused");

    let (swapped, notes) = replaced_without_exchange(&clash, unplugged(&clash.scratch));

    assert!(matches!(swapped, Swapped::NotReplaced), "{swapped:?}");
    assert_eq!(problems(&notes), [ProblemCode::NotReplaced], "{notes:?}");
    assert_eq!(fs::read_to_string(clash.into.join("a.txt")).unwrap(), "old");
    assert_eq!(
        fs::read_to_string(clash.staging.join("a.txt")).unwrap(),
        "new"
    );
}

#[test]
fn without_exchange_a_new_one_that_cant_take_the_name_brings_the_old_one_back() {
    let clash = clash("replace-no-exchange-back");
    fs::remove_file(clash.staging.join("a.txt")).unwrap();
    let (swapped, notes) = replaced_without_exchange(&clash, drive_trash_of(&clash));

    assert!(matches!(swapped, Swapped::NotReplaced), "{swapped:?}");
    assert_eq!(problems(&notes), [ProblemCode::NotReplaced], "{notes:?}");
    assert_eq!(fs::read_to_string(clash.into.join("a.txt")).unwrap(), "old");
    let trash = trash::own_drive_trash(&clash.scratch.0);
    assert!(names_in(&trash.join("files")).is_empty());
    assert!(names_in(&trash.join("info")).is_empty());
}

#[test]
fn without_exchange_a_place_with_no_trash_is_replaced_for_good() {
    let clash = clash("replace-no-exchange-no-trash");
    let place = TrashPlace::NoTrashHere {
        why: "network places have no Trash here",
    };

    let (swapped, notes) = replaced_without_exchange(&clash, place);

    assert!(matches!(swapped, Swapped::InPlace), "{swapped:?}");
    assert_eq!(
        problems(&notes),
        [ProblemCode::ReplacedForGood],
        "{notes:?}"
    );
    assert_eq!(fs::read_to_string(clash.into.join("a.txt")).unwrap(), "new");
}

#[test]
fn an_item_that_fails_after_its_part_file_exists_leaves_no_part_file() {
    let scratch = Scratch::new("failed-item-part");
    let into = scratch.dir("into");
    let unreadable = Path::new("/proc/self/mem");

    let notes = run(request(JobKind::Copy, &[unreadable], Some(&into)), None);

    assert!(!problems(&notes).is_empty(), "{notes:?}");
    assert!(names_in(&into).is_empty(), "{:?}", names_in(&into));
}

#[test]
fn a_replace_cut_off_by_a_stop_keeps_both_files() {
    let scratch = Scratch::new("replace-cut-off");
    let journals = scratch.dir("journal");
    let into = scratch.dir("into");
    fs::write(into.join("a.txt"), "new").unwrap();
    fs::write(into.join(".a.txt.mars-swap-7"), "old").unwrap();
    fs::write(into.join(".b.txt.mars-part-7"), "half").unwrap();
    let request = request(JobKind::Copy, &[], Some(&into));
    Journal::begin(&journals, JobId(7), &request, 1.0).unwrap();

    let cut = journal::cut_off_jobs(&journals);

    assert_eq!(names_in(&into), ["a 2.txt", "a.txt"]);
    assert_eq!(fs::read_to_string(into.join("a 2.txt")).unwrap(), "old");
    let codes: Vec<_> = cut[0].problems.iter().map(|problem| problem.code).collect();
    assert_eq!(codes, [ProblemCode::KeptBoth]);
}

fn inside_a_trash() -> TrashPlace {
    TrashPlace::Refused {
        why: "it is already in the Trash",
    }
}

#[test]
fn without_exchange_a_file_inside_a_trash_is_left_as_it_was() {
    let clash = clash("replace-no-exchange-in-trash");

    let (swapped, notes) = replaced_without_exchange(&clash, inside_a_trash());

    assert!(matches!(swapped, Swapped::NotReplaced), "{swapped:?}");
    assert_eq!(problems(&notes), [ProblemCode::NotReplaced], "{notes:?}");
    assert_eq!(fs::read_to_string(clash.into.join("a.txt")).unwrap(), "old");
    assert_eq!(
        fs::read_to_string(clash.staging.join("a.txt")).unwrap(),
        "new"
    );
}

#[test]
fn a_copy_onto_a_file_inside_a_trash_keeps_the_old_file() {
    let scratch = Scratch::new("replace-in-trash");
    let disk = scratch.dir("disk");
    let into = scratch.dir("into");
    fs::write(disk.join("a.txt"), "new").unwrap();
    fs::write(into.join("a.txt"), "old").unwrap();

    let notes = run_trashing_into(
        request(JobKind::Copy, &[&disk.join("a.txt")], Some(&into)),
        ClashAnswer::Replace,
        inside_a_trash(),
    );

    assert_eq!(problems(&notes), [ProblemCode::NotReplaced], "{notes:?}");
    assert_eq!(fs::read_to_string(into.join("a.txt")).unwrap(), "old");
    assert_eq!(names_in(&into), ["a.txt"]);
}

#[test]
fn replace_all_keeps_both_for_a_name_taken_after_the_scan() {
    let scratch = Scratch::new("replace-all-late");
    let disk = scratch.dir("disk");
    let into = scratch.dir("into");
    for name in ["a.txt", "b.txt"] {
        fs::write(disk.join(name), "new").unwrap();
    }
    fs::write(into.join("a.txt"), "old").unwrap();
    let late = into.join("b.txt");

    let notes = run_asked(
        request(
            JobKind::Copy,
            &[&disk.join("a.txt"), &disk.join("b.txt")],
            Some(&into),
        ),
        |_| {
            fs::write(&late, "late").unwrap();
            Answer::All(ClashAnswer::Replace)
        },
    );

    assert_eq!(problems(&notes), [ProblemCode::KeptBoth], "{notes:?}");
    assert_eq!(fs::read_to_string(into.join("a.txt")).unwrap(), "new");
    assert_eq!(fs::read_to_string(&late).unwrap(), "late");
    assert_eq!(fs::read_to_string(into.join("b 2.txt")).unwrap(), "new");
}

#[test]
fn a_swap_that_cant_go_back_leaves_the_new_one_in_place() {
    let clash = clash("replace-stays");
    let from = Folder::open(&clash.staging).unwrap();
    let into = Folder::open(&clash.into).unwrap();
    let placer = Placer::new(JobId(1), MountKind::Local);
    let (work, mut noted, _owner) = work(request(JobKind::Copy, &[], None), None);
    let work = work.trashing_into(unplugged(&clash.scratch));
    let name = OsStr::new("a.txt");
    let way = Way {
        from: &from,
        name,
        into: &into,
        target: name,
    };
    let Ok(swap) = placer.swapped(&work, way) else {
        panic!("the swap didn't start");
    };
    fs::rename(
        clash.into.join(".a.txt.mars-swap-1"),
        clash.scratch.0.join("old.txt"),
    )
    .unwrap();

    let swapped = swap.settled();

    assert!(matches!(swapped, Swapped::InPlace), "{swapped:?}");
    assert_eq!(fs::read_to_string(clash.into.join("a.txt")).unwrap(), "new");
    let notes = received(&mut noted);
    assert_eq!(problems(&notes), [ProblemCode::Failed], "{notes:?}");
}

#[test]
fn a_replace_without_exchange_cut_off_says_where_the_old_one_went() {
    let scratch = Scratch::new("replace-mark");
    let journals = scratch.dir("journal");
    let into = scratch.dir("into");
    let request = request(JobKind::Copy, &[], Some(&into));
    let mut journal = Journal::begin(&journals, JobId(7), &request, 1.0).unwrap();
    journal.replacing(&into.join("a.txt")).unwrap();

    let cut = journal::cut_off_jobs(&journals);

    let named: Vec<_> = cut[0]
        .problems
        .iter()
        .map(|problem| (problem.code, problem.path.clone()))
        .collect();
    assert_eq!(named, [(ProblemCode::CutOff, into.join("a.txt"))]);
}

#[test]
fn a_finished_replace_without_exchange_is_not_named_after_a_cut() {
    let scratch = Scratch::new("replace-mark-done");
    let journals = scratch.dir("journal");
    let into = scratch.dir("into");
    fs::write(into.join("a.txt"), "new").unwrap();
    let request = request(JobKind::Copy, &[], Some(&into));
    let mut journal = Journal::begin(&journals, JobId(7), &request, 1.0).unwrap();
    journal.replacing(&into.join("a.txt")).unwrap();

    let cut = journal::cut_off_jobs(&journals);

    assert!(cut[0].problems.is_empty(), "{:?}", cut[0].problems);
}

#[test]
fn without_exchange_the_replace_is_journaled_before_the_old_file_goes_to_the_trash() {
    let clash = clash("replace-mark-first");

    let journaled = journaled_replace_without_exchange(&clash, drive_trash_of(&clash));

    assert!(
        journaled.mark_at_trash_step.is_string(),
        "{}",
        journaled.mark_at_trash_step
    );
    assert!(matches!(journaled.swapped, Swapped::Trashed(_)));
}

#[test]
fn a_replace_without_exchange_the_trash_refuses_drops_its_journal_mark() {
    let clash = clash("replace-mark-refused");
    let trash = trash::own_drive_trash(&clash.scratch.0);
    fs::create_dir_all(trash.join("files")).unwrap();
    fs::create_dir_all(trash.join("info")).unwrap();
    fs::set_permissions(trash.join("info"), fs::Permissions::from_mode(0o500)).unwrap();

    let journaled = journaled_replace_without_exchange(&clash, drive_trash_of(&clash));

    assert!(matches!(journaled.swapped, Swapped::NotReplaced));
    assert_eq!(fs::read_to_string(clash.into.join("a.txt")).unwrap(), "old");
    assert!(journaled.mark_after.is_null(), "{}", journaled.mark_after);
}

#[test]
fn a_finished_replace_without_exchange_drops_its_journal_mark() {
    let clash = clash("replace-mark-dropped");

    let journaled = journaled_replace_without_exchange(&clash, drive_trash_of(&clash));

    assert!(matches!(journaled.swapped, Swapped::Trashed(_)));
    assert!(journaled.mark_after.is_null(), "{}", journaled.mark_after);
}

#[test]
fn a_replace_without_exchange_that_puts_the_old_one_back_drops_its_journal_mark() {
    let clash = clash("replace-mark-put-back");
    fs::remove_file(clash.staging.join("a.txt")).unwrap();

    let journaled = journaled_replace_without_exchange(&clash, drive_trash_of(&clash));

    assert!(matches!(journaled.swapped, Swapped::NotReplaced));
    assert_eq!(fs::read_to_string(clash.into.join("a.txt")).unwrap(), "old");
    assert!(journaled.mark_after.is_null(), "{}", journaled.mark_after);
}

#[test]
fn a_replace_trusts_a_fresh_mount_table_over_the_jobs_cached_one_before_deleting() {
    let clash = clash("replace-fresh-table");
    let gone_network_mount = Mount {
        top: clash.scratch.0.clone(),
        file_system: "fuse.sshfs".to_owned(),
        source: String::new(),
        super_options: String::new(),
        read_only: false,
    };
    let stale = MountTable::new(vec![gone_network_mount], &trash::home_trash());
    let (work, mut noted, _owner) = work(request(JobKind::Copy, &[], None), None);

    let swapped = replaced_in(&work.with_cached_mounts(stale), &clash);

    let notes = received(&mut noted);
    let Swapped::Trashed(old) = swapped else {
        panic!("not trashed: {swapped:?} {notes:?}");
    };
    assert!(problems(&notes).is_empty(), "{notes:?}");
    let in_trash = old.trash.join("files").join(&old.name);
    assert_eq!(fs::read_to_string(&in_trash).unwrap(), "old");
    fs::remove_file(in_trash).unwrap();
    fs::remove_file(
        old.trash
            .join("info")
            .join(trash::info_name(OsStr::new(&old.name))),
    )
    .unwrap();
}
