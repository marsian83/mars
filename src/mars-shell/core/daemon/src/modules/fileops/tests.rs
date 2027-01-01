use std::ffi::OsStr;
use std::fs;
use std::io::{Seek, SeekFrom, Write};
use std::ops::Deref;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;

use rustix::fs::{FileType, Mode};
use serde_json::{Value, json};

use super::clash_list;
use super::fat::Fat;
use super::job::{Answer, ClashAnswer, Halt, JobId, JobKind, ProblemCode, Request};
use super::mounts::MountKind;
use super::plan;
use super::tree_copy::{Building, Copier, Landing};
use super::undo_tests::forget_trashed_from;
use super::walking::Folder;
use super::work::{Controls, End, Note, Work};
use super::worker;
use crate::util::jobs::{PauseGate, StopOnDrop};

pub(super) struct Scratch(pub(super) PathBuf);

impl Scratch {
    pub(super) fn new(name: &str) -> Scratch {
        Scratch::under(&std::env::temp_dir(), name)
    }

    pub(super) fn under(base: &Path, name: &str) -> Scratch {
        let root = base.join(format!("mars-fileops-{}-{name}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        fs::create_dir_all(&root).unwrap();
        Scratch(root)
    }

    pub(super) fn dir(&self, name: &str) -> PathBuf {
        let dir = self.0.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

impl Deref for Scratch {
    type Target = PathBuf;

    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        forget_trashed_from(&self.0);
        for entry in walk(&self.0) {
            fs::set_permissions(&entry, fs::Permissions::from_mode(0o755)).ok();
        }
        fs::remove_dir_all(&self.0).ok();
    }
}

fn walk(root: &Path) -> Vec<PathBuf> {
    let mut found = vec![root.to_path_buf()];
    let Ok(entries) = fs::read_dir(root) else {
        return found;
    };
    for entry in entries.flatten() {
        if entry.file_type().unwrap().is_dir() {
            found.extend(walk(&entry.path()));
        } else {
            found.push(entry.path());
        }
    }
    found
}

pub(super) fn request(kind: JobKind, sources: &[&Path], into: Option<&Path>) -> Request {
    let mut request = Request {
        kind,
        sources: sources.iter().map(|source| source.to_path_buf()).collect(),
        into: into.map(Path::to_path_buf),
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
    };
    request.print_the_chosen_items();
    request
}

pub(super) fn work(
    request: Request,
    answer: Option<Answer>,
) -> (
    Work,
    tokio::sync::mpsc::UnboundedReceiver<(JobId, Note)>,
    StopOnDrop,
) {
    let (notes, noted) = tokio::sync::mpsc::unbounded_channel();
    let (answers, answered) = mpsc::channel();
    if let Some(answer) = answer {
        answers.send(answer).unwrap();
    }
    let owner = StopOnDrop::default();
    let work = Work::new(
        JobId(1),
        request,
        Arc::default(),
        Controls {
            stop: owner.flag(),
            pause: PauseGate::default(),
            answers: answered,
            notes,
        },
    );
    (work, noted, owner)
}

pub(super) fn run(request: Request, answer: Option<ClashAnswer>) -> Vec<Note> {
    let (work, mut noted, _owner) = work(request, answer.map(Answer::All));
    worker::run(&work);
    let mut notes = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        notes.push(note);
    }
    notes
}

pub(super) fn run_asked(request: Request, answer: impl Fn(&[Value]) -> Answer) -> Vec<Note> {
    let (notes, mut noted) = tokio::sync::mpsc::unbounded_channel();
    let (answers, answered) = mpsc::channel();
    let owner = StopOnDrop::default();
    let stop = owner.flag();
    let running = std::thread::spawn(move || {
        let controls = Controls {
            stop,
            pause: PauseGate::default(),
            answers: answered,
            notes,
        };
        worker::run(&Work::new(JobId(1), request, Arc::default(), controls));
    });
    let mut seen = Vec::new();
    while let Some((_, note)) = noted.blocking_recv() {
        if let Note::Asking { rows, .. } = &note {
            answers.send(answer(rows)).unwrap();
        }
        seen.push(note);
    }
    running.join().unwrap();
    seen
}

fn asked_rows(notes: &[Note]) -> Vec<Value> {
    notes
        .iter()
        .find_map(|note| match note {
            Note::Asking { rows, .. } => Some(rows.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn id_of(rows: &[Value], name: &str) -> u64 {
    rows.iter()
        .find(|row| row["name"] == name)
        .and_then(|row| row["id"].as_u64())
        .unwrap_or_else(|| panic!("no row {name} in {rows:?}"))
}

pub(super) fn problems(notes: &[Note]) -> Vec<ProblemCode> {
    notes
        .iter()
        .filter_map(|note| match note {
            Note::Problem(problem) => Some(problem.code),
            _ => None,
        })
        .collect()
}

pub(super) fn ended(notes: &[Note]) -> End {
    notes
        .iter()
        .find_map(|note| match note {
            Note::Ended(end) => Some(*end),
            _ => None,
        })
        .unwrap()
}

fn part_files(root: &Path) -> Vec<PathBuf> {
    walk(root)
        .into_iter()
        .filter(|path| path.to_string_lossy().contains(".mars-part-"))
        .collect()
}

#[test]
fn a_copied_tree_keeps_links_verbatim_fifos_modes_and_nanosecond_times() {
    let scratch = Scratch::new("fidelity");
    let source = scratch.dir("from/Album");
    let into = scratch.dir("to");
    fs::write(source.join("a.txt"), "hello").unwrap();
    fs::set_permissions(source.join("a.txt"), fs::Permissions::from_mode(0o640)).unwrap();
    let times = fs::FileTimes::new()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::new(1_700_000_000, 123_456_789));
    fs::File::options()
        .write(true)
        .open(source.join("a.txt"))
        .unwrap()
        .set_times(times)
        .unwrap();
    symlink("a.txt", source.join("relative")).unwrap();
    symlink("/nowhere/at/all", source.join("dangling")).unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        source.join("pipe"),
        FileType::Fifo,
        Mode::from_raw_mode(0o600),
        0,
    )
    .unwrap();
    let locked = scratch.dir("from/Album/locked");
    fs::write(locked.join("inside"), "x").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();

    let notes = run(request(JobKind::Copy, &[&source], Some(&into)), None);

    assert_eq!(ended(&notes), End::Done);
    assert!(problems(&notes).is_empty(), "{notes:?}");
    let copied = into.join("Album");
    assert_eq!(fs::read_to_string(copied.join("a.txt")).unwrap(), "hello");
    let file = fs::metadata(copied.join("a.txt")).unwrap();
    assert_eq!(file.mode() & 0o777, 0o640);
    assert_eq!(
        (file.mtime(), file.mtime_nsec()),
        (1_700_000_000, 123_456_789)
    );
    assert_eq!(
        fs::read_link(copied.join("relative")).unwrap(),
        Path::new("a.txt")
    );
    assert_eq!(
        fs::read_link(copied.join("dangling")).unwrap(),
        Path::new("/nowhere/at/all")
    );
    assert!(
        fs::symlink_metadata(copied.join("pipe"))
            .unwrap()
            .file_type()
            .is_fifo()
    );
    assert_eq!(
        fs::metadata(copied.join("locked")).unwrap().mode() & 0o777,
        0o555
    );
    assert_eq!(
        fs::read_to_string(copied.join("locked/inside")).unwrap(),
        "x"
    );
    assert!(part_files(&scratch.0).is_empty());
}

#[test]
fn a_symlinked_root_is_copied_as_a_link_and_never_followed() {
    let scratch = Scratch::new("root-link");
    let real = scratch.dir("real");
    fs::write(real.join("secret"), "s").unwrap();
    let from = scratch.dir("from");
    symlink(&real, from.join("shortcut")).unwrap();
    let into = scratch.dir("to");

    let notes = run(
        request(JobKind::Copy, &[&from.join("shortcut")], Some(&into)),
        None,
    );

    assert_eq!(ended(&notes), End::Done);
    assert_eq!(fs::read_link(into.join("shortcut")).unwrap(), real);
    let deleted = run(request(JobKind::Delete, &[&from], None), None);
    assert_eq!(ended(&deleted), End::Done);
    assert!(!from.exists());
    assert_eq!(fs::read_to_string(real.join("secret")).unwrap(), "s");
}

#[test]
fn a_folder_cant_go_into_itself_even_through_a_symlinked_target() {
    let scratch = Scratch::new("itself");
    let folder = scratch.dir("Projects");
    let inner = scratch.dir("Projects/deep/er");
    symlink(&inner, scratch.0.join("alias")).unwrap();
    for into in [inner.clone(), scratch.0.join("alias"), folder.clone()] {
        let refused = plan::admitted(&request(JobKind::Copy, &[&folder], Some(&into))).unwrap_err();
        assert_eq!(refused.code, "into_itself", "{}", into.display());
    }
    let missing = plan::admitted(&request(
        JobKind::Move,
        &[&scratch.0.join("nope")],
        Some(&inner),
    ));
    assert_eq!(missing.unwrap_err().code, "not_found");
    assert!(plan::admitted(&request(JobKind::Copy, &[&inner], Some(&scratch.0))).is_ok());
}

#[test]
fn clashes_are_counted_through_merged_folders_and_answered_once() {
    let scratch = Scratch::new("clashes");
    let source = scratch.dir("from/Photos/2024");
    fs::write(source.join("a.jpg"), "new a").unwrap();
    fs::write(source.join("b.jpg"), "new b").unwrap();
    fs::write(scratch.0.join("from/Photos/top.txt"), "new top").unwrap();
    let target = scratch.dir("to/Photos/2024");
    fs::write(target.join("a.jpg"), "old a").unwrap();
    fs::write(scratch.0.join("to/Photos/top.txt"), "old top").unwrap();
    fs::write(target.join("mine.jpg"), "mine").unwrap();
    let photos = scratch.0.join("from/Photos");
    let into = scratch.0.join("to");

    let skipped = run(
        request(JobKind::Copy, &[&photos], Some(&into)),
        Some(ClashAnswer::Skip),
    );
    assert!(
        skipped
            .iter()
            .any(|note| matches!(note, Note::Asking { clashes: 2, .. })),
        "{skipped:?}"
    );
    assert_eq!(fs::read_to_string(target.join("a.jpg")).unwrap(), "old a");
    assert_eq!(fs::read_to_string(target.join("b.jpg")).unwrap(), "new b");
    assert_eq!(fs::read_to_string(target.join("mine.jpg")).unwrap(), "mine");

    let kept = run(
        request(JobKind::Copy, &[&photos], Some(&into)),
        Some(ClashAnswer::KeepBoth),
    );
    assert_eq!(ended(&kept), End::Done);
    assert_eq!(fs::read_to_string(target.join("a 2.jpg")).unwrap(), "new a");
    assert_eq!(fs::read_to_string(target.join("b 2.jpg")).unwrap(), "new b");
    assert_eq!(
        fs::read_to_string(into.join("Photos/top 2.txt")).unwrap(),
        "new top"
    );
    assert!(part_files(&scratch.0).is_empty());
}

#[test]
fn a_preset_answer_never_asks() {
    let scratch = Scratch::new("preset");
    let from = scratch.dir("from");
    let into = scratch.dir("to");
    fs::write(from.join("a.txt"), "new").unwrap();
    fs::write(into.join("a.txt"), "old").unwrap();
    let mut asked = request(JobKind::Copy, &[&from.join("a.txt")], Some(&into));
    asked.on_clash = Some(ClashAnswer::KeepBoth);
    let notes = run(asked, None);
    assert!(!notes.iter().any(|note| matches!(note, Note::Asking { .. })));
    assert_eq!(fs::read_to_string(into.join("a 2.txt")).unwrap(), "new");
}

#[test]
fn duplicates_are_numbered_and_folders_never_merge_into_themselves() {
    let scratch = Scratch::new("duplicate");
    let folder = scratch.dir("Docs");
    fs::write(folder.join("backup.tar.gz"), "tar").unwrap();
    fs::write(folder.join("note.txt"), "n").unwrap();
    let notes = run(
        request(
            JobKind::Duplicate,
            &[&folder, &folder.join("backup.tar.gz")],
            None,
        ),
        None,
    );
    assert_eq!(ended(&notes), End::Done);
    assert_eq!(
        fs::read_to_string(scratch.0.join("Docs 2/note.txt")).unwrap(),
        "n"
    );
    assert_eq!(
        fs::read_to_string(folder.join("backup 2.tar.gz")).unwrap(),
        "tar"
    );
    assert!(!folder.join("Docs").exists());
}

#[test]
fn a_copy_into_its_own_folder_keeps_both() {
    let scratch = Scratch::new("same-file");
    let folder = scratch.dir("here");
    fs::write(folder.join("a.txt"), "a").unwrap();
    let notes = run(
        request(JobKind::Copy, &[&folder.join("a.txt")], Some(&folder)),
        None,
    );
    assert!(!notes.iter().any(|note| matches!(note, Note::Asking { .. })));
    assert_eq!(fs::read_to_string(folder.join("a 2.txt")).unwrap(), "a");
}

#[test]
fn a_canceled_copy_leaves_no_part_files() {
    let scratch = Scratch::new("cancel");
    let source = scratch.dir("from/Big");
    fs::write(source.join("data.bin"), vec![7_u8; 4096]).unwrap();
    let into = scratch.dir("to");
    let (work, _noted, owner) = work(request(JobKind::Copy, &[&source], Some(&into)), None);
    owner.flag().set();
    let mut copier = Copier::new(&work, MountKind::Local);
    let from = Folder::open(&scratch.0.join("from")).unwrap();
    let target = Folder::open(&into).unwrap();
    let copied = copier.copy_item(
        &from,
        OsStr::new("Big"),
        Landing::new(&target, Building::Shared, None),
    );
    assert_eq!(copied, Err(Halt::Canceled));
    assert_eq!(
        part_files(&into).len(),
        1,
        "the half-made folder; its unfinished file is already gone"
    );
    copier.placer.clean_up().unwrap();
    assert!(part_files(&into).is_empty());
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
}

#[test]
fn holes_stay_holes() {
    let scratch = Scratch::new("sparse");
    let from = scratch.dir("from");
    let into = scratch.dir("to");
    let size: u64 = 64 << 20;
    let mut file = fs::File::create(from.join("disk.img")).unwrap();
    file.set_len(size).unwrap();
    file.seek(SeekFrom::Start(size / 2)).unwrap();
    file.write_all(&[1; 4096]).unwrap();
    drop(file);

    let notes = run(
        request(JobKind::Copy, &[&from.join("disk.img")], Some(&into)),
        None,
    );

    assert_eq!(ended(&notes), End::Done);
    let copied = fs::metadata(into.join("disk.img")).unwrap();
    assert_eq!(copied.len(), size);
    assert!(
        copied.blocks() * 512 < 1 << 20,
        "{} blocks",
        copied.blocks()
    );
    assert_eq!(
        fs::read(into.join("disk.img")).unwrap(),
        fs::read(from.join("disk.img")).unwrap()
    );
}

#[test]
fn a_move_across_devices_copies_then_removes_the_source() {
    let other_device = Path::new("/dev/shm");
    let scratch = Scratch::new("across");
    let Ok(shm) = fs::metadata(other_device) else {
        return;
    };
    if shm.dev() == fs::metadata(&scratch.0).unwrap().dev() {
        return;
    }
    let far = Scratch::under(other_device, "across");
    let source = scratch.dir("Trip");
    fs::write(source.join("a.jpg"), "a").unwrap();
    symlink("a.jpg", source.join("latest")).unwrap();

    let notes = run(request(JobKind::Move, &[&source], Some(&far.0)), None);

    assert_eq!(ended(&notes), End::Done, "{notes:?}");
    assert!(!source.exists());
    assert_eq!(fs::read_to_string(far.0.join("Trip/a.jpg")).unwrap(), "a");
    assert_eq!(
        fs::read_link(far.0.join("Trip/latest")).unwrap(),
        Path::new("a.jpg")
    );
    let admitted = plan::admitted(&request(
        JobKind::Move,
        &[&far.0.join("Trip")],
        Some(&scratch.0),
    ));
    assert!(
        admitted.unwrap().is_some(),
        "a cross-device move waits in its lane"
    );
}

#[test]
fn a_move_on_one_device_renames_merges_and_skips_the_queue() {
    let scratch = Scratch::new("rename");
    let source = scratch.dir("from/Music/Band");
    fs::write(source.join("song.ogg"), "new").unwrap();
    let target = scratch.dir("to/Music");
    fs::write(target.join("keep.ogg"), "keep").unwrap();
    let music = scratch.0.join("from/Music");
    let into = scratch.0.join("to");
    assert_eq!(
        plan::admitted(&request(JobKind::Move, &[&music], Some(&into))).unwrap(),
        None
    );

    let notes = run(request(JobKind::Move, &[&music], Some(&into)), None);

    assert_eq!(ended(&notes), End::Done);
    assert!(!music.exists());
    assert_eq!(
        fs::read_to_string(target.join("Band/song.ogg")).unwrap(),
        "new"
    );
    assert_eq!(fs::read_to_string(target.join("keep.ogg")).unwrap(), "keep");
}

#[test]
fn sockets_and_devices_are_skipped_as_special() {
    let scratch = Scratch::new("special");
    let from = scratch.dir("from");
    let into = scratch.dir("to");
    let socket = std::os::unix::net::UnixListener::bind(from.join("sock")).unwrap();
    let notes = run(request(JobKind::Copy, &[&from], Some(&into)), None);
    drop(socket);
    assert_eq!(problems(&notes), vec![ProblemCode::Special]);
    assert!(into.join("from").is_dir());
    assert!(!into.join("from/sock").exists());
}

#[test]
fn compare_lists_each_clashing_file_through_merged_folders_and_answers_each() {
    let scratch = Scratch::new("compare");
    let source = scratch.dir("from/Photos/2024");
    fs::write(source.join("a.jpg"), "new a").unwrap();
    fs::write(source.join("b.jpg"), "new b").unwrap();
    fs::write(scratch.0.join("from/Photos/top.txt"), "new top").unwrap();
    let target = scratch.dir("to/Photos/2024");
    fs::write(target.join("a.jpg"), "old a").unwrap();
    fs::write(target.join("b.jpg"), "old b").unwrap();
    fs::write(scratch.0.join("to/Photos/top.txt"), "old top").unwrap();
    let photos = scratch.0.join("from/Photos");
    let into = scratch.0.join("to");

    let notes = run_asked(request(JobKind::Copy, &[&photos], Some(&into)), |rows| {
        Answer::Each(
            clash_list::ticks(
                &json!([
                    [id_of(rows, "Photos/2024/a.jpg"), "skip"],
                    [id_of(rows, "Photos/2024/b.jpg"), "keep_both"],
                    [id_of(rows, "Photos/top.txt"), "skip"],
                ]),
                rows.len(),
            )
            .unwrap(),
        )
    });

    let rows = asked_rows(&notes);
    assert_eq!(
        rows.len(),
        3,
        "folders merge, so only files are rows: {rows:?}"
    );
    let a = &rows[usize::try_from(id_of(&rows, "Photos/2024/a.jpg")).unwrap()];
    assert_eq!(a["reason"], "exists");
    assert_eq!(a["replaceable"], true);
    assert_eq!(a["source"]["size"], 5);
    assert_eq!(a["target"]["kind"], "file");
    assert_eq!(
        a["into_path"],
        target.join("a.jpg").to_string_lossy().as_ref()
    );
    assert!(a["source"]["mime"].is_string() && a["target"]["modified"].is_i64());
    assert_eq!(a["source"]["image"], true);
    assert_eq!(a["target"]["image"], true);
    assert_eq!(ended(&notes), End::Done, "{notes:?}");
    assert_eq!(fs::read_to_string(target.join("a.jpg")).unwrap(), "old a");
    assert_eq!(fs::read_to_string(target.join("b.jpg")).unwrap(), "old b");
    assert_eq!(fs::read_to_string(target.join("b 2.jpg")).unwrap(), "new b");
    assert_eq!(
        fs::read_to_string(into.join("Photos/top.txt")).unwrap(),
        "old top"
    );
    assert!(part_files(&scratch.0).is_empty());
}

#[test]
fn a_move_answered_per_item_keeps_skipped_sources_and_moves_the_rest() {
    let scratch = Scratch::new("compare-move");
    let from = scratch.dir("from");
    let into = scratch.dir("to");
    fs::write(from.join("a.txt"), "new a").unwrap();
    fs::write(from.join("b.txt"), "new b").unwrap();
    fs::write(into.join("a.txt"), "old a").unwrap();
    fs::write(into.join("b.txt"), "old b").unwrap();

    let notes = run_asked(
        request(
            JobKind::Move,
            &[&from.join("a.txt"), &from.join("b.txt")],
            Some(&into),
        ),
        |rows| {
            let mut ticks = vec![ClashAnswer::Skip; rows.len()];
            ticks[usize::try_from(id_of(rows, "b.txt")).unwrap()] = ClashAnswer::KeepBoth;
            Answer::Each(ticks)
        },
    );

    assert_eq!(ended(&notes), End::Done, "{notes:?}");
    assert_eq!(fs::read_to_string(from.join("a.txt")).unwrap(), "new a");
    assert_eq!(fs::read_to_string(into.join("a.txt")).unwrap(), "old a");
    assert!(!from.join("b.txt").exists());
    assert_eq!(fs::read_to_string(into.join("b 2.txt")).unwrap(), "new b");
    assert!(problems(&notes).is_empty(), "{notes:?}");
}

#[test]
fn names_fat_cant_hold_are_listed_and_land_under_the_proposed_name() {
    let scratch = Scratch::new("fat-names");
    let trip = scratch.dir("from/Trip: Goa");
    fs::write(trip.join("ok.jpg"), "ok").unwrap();
    fs::write(trip.join("why?.txt"), "why").unwrap();
    fs::write(trip.join("skip|me"), "skip").unwrap();
    let into = scratch.dir("to");
    let (work, _noted, _owner) = work(request(JobKind::Copy, &[&trip], Some(&into)), None);
    let target = Folder::open(&into).unwrap();

    let plan = plan::scanned_for(&work, Some(&target), Some(Fat::Fat32)).unwrap();
    let mut names: Vec<_> = plan
        .clashes
        .iter()
        .map(|clash| clash.name.clone())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["Trip: Goa", "Trip: Goa/skip|me", "Trip: Goa/why?.txt"]
    );
    let rows = clash_list::rows(
        &plan.clashes,
        &super::super::files::mime::MimeDb::from_folders(Vec::new()),
    );
    let top = &rows[usize::try_from(id_of(&rows, "Trip: Goa")).unwrap()];
    assert_eq!(top["reason"], "bad_name");
    assert_eq!(top["proposed"], "Trip_ Goa");
    assert_eq!(top["replaceable"], false);
    assert!(top["target"].is_null());

    let skip_me = plan
        .clashes
        .iter()
        .position(|clash| clash.name.ends_with("skip|me"))
        .unwrap();
    let mut ticks = vec![ClashAnswer::KeepBoth; plan.clashes.len()];
    ticks[skip_me] = ClashAnswer::Skip;
    let mut copier = Copier::new(&work, MountKind::Local);
    copier.fat = plan.fat;
    copier.answers = std::borrow::Cow::Owned(clash_list::Answers::each(
        &plan.clashes,
        ticks.into_iter().map(Some),
    ));
    let from = Folder::open(&scratch.0.join("from")).unwrap();
    copier
        .copy_item(
            &from,
            OsStr::new("Trip: Goa"),
            Landing::new(&target, Building::Shared, None),
        )
        .unwrap();

    let landed = into.join("Trip_ Goa");
    assert_eq!(fs::read_to_string(landed.join("ok.jpg")).unwrap(), "ok");
    assert_eq!(fs::read_to_string(landed.join("why_.txt")).unwrap(), "why");
    assert!(!landed.join("skip_me").exists());
    assert_eq!(fs::read_dir(&into).unwrap().count(), 1);
    assert!(part_files(&scratch.0).is_empty());
}

#[test]
fn a_rerun_on_fat_makes_no_second_copy_of_what_was_renamed_inside_a_folder() {
    let scratch = Scratch::new("fat-rerun");
    let trip = scratch.dir("from/Trip");
    fs::write(trip.join("why?.txt"), "why").unwrap();
    fs::create_dir(trip.join("Day: 1")).unwrap();
    fs::write(trip.join("Day: 1/how?.txt"), "how").unwrap();
    let into = scratch.dir("to");
    let target = Folder::open(&into).unwrap();
    let from = Folder::open(&scratch.0.join("from")).unwrap();
    let mut asked = request(JobKind::Copy, &[&trip], Some(&into));
    for try_ in 1..=3 {
        let (work, mut noted, _owner) = work(asked.clone(), None);
        let plan = plan::scanned_for(&work, Some(&target), Some(Fat::Fat32)).unwrap();
        let mut copier = Copier::new(&work, MountKind::Local);
        copier.fat = plan.fat;
        let ticks = plan.clashes.iter().map(|_| Some(ClashAnswer::KeepBoth));
        copier.answers = std::borrow::Cow::Owned(clash_list::Answers::each(&plan.clashes, ticks));
        let landing = Landing::new(&target, Building::Shared, None);
        copier
            .copy_item(&from, OsStr::new("Trip"), landing)
            .unwrap();
        while let Ok((_, note)) = noted.try_recv() {
            if let Note::SettledClash(settled) = note {
                asked.settled_clashes.push(settled);
            }
        }
        let names = |folder: &str| {
            let mut names: Vec<_> = (fs::read_dir(into.join(folder)).unwrap().flatten())
                .map(|entry| entry.file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        assert_eq!(names("Trip"), ["Day_ 1", "why_.txt"], "try {try_}");
        assert_eq!(names("Trip/Day_ 1"), ["how_.txt"], "try {try_}");
    }
}

#[test]
fn a_file_over_4_gib_is_refused_for_fat32_before_a_byte_is_written() {
    let scratch = Scratch::new("fat-size");
    let from = scratch.dir("from");
    let into = scratch.dir("to");
    let file = fs::File::create(from.join("movie.mkv")).unwrap();
    file.set_len(5 << 30).unwrap();
    drop(file);
    fs::write(from.join("small.txt"), "small").unwrap();
    let (work, mut noted, _owner) = work(
        request(JobKind::Copy, &[&from.join("movie.mkv")], Some(&into)),
        None,
    );
    let mut copier = Copier::new(&work, MountKind::Local);
    copier.fat = Some(Fat::Fat32);
    let target = Folder::open(&into).unwrap();

    for name in ["movie.mkv", "small.txt"] {
        copier
            .copy_item(
                &Folder::open(&from).unwrap(),
                OsStr::new(name),
                Landing::new(&target, Building::Shared, None),
            )
            .unwrap();
    }

    let mut refused = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        if let Note::Problem(problem) = note {
            refused.push((problem.code, problem.msg));
        }
    }
    assert_eq!(refused.len(), 1, "{refused:?}");
    assert_eq!(refused[0].0, ProblemCode::TooBig);
    assert!(refused[0].1.contains("4 GB"));
    assert!(!into.join("movie.mkv").exists());
    assert_eq!(fs::read_to_string(into.join("small.txt")).unwrap(), "small");
    assert!(part_files(&scratch.0).is_empty());
    assert_eq!(work.progress.snapshot(true).bytes_done, 5);
}
