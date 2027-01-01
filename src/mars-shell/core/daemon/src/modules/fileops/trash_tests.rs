use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::super::trash::lookup::KnownTrash;
use super::job::{Answer, ClashAnswer, JobId, JobKind, ProblemCode, Request};
use super::job_row::Job;
use super::purging;
use super::replace_tests::{elsewhere, names_in, unplugged};
use super::restoring;
use super::tests::{Scratch, problems, work};
use super::trashed::TrashedItem;
use super::work::Note;
use crate::util::fingerprint::Fingerprint;

struct Drive {
    top: PathBuf,
    trash: PathBuf,
}

impl Drive {
    fn new(scratch: &Scratch, name: &str) -> Drive {
        let top = scratch.dir(name);
        let trash = top.join(".Trash-test");
        fs::create_dir_all(trash.join("files")).unwrap();
        fs::create_dir_all(trash.join("info")).unwrap();
        Drive { top, trash }
    }

    fn known(&self) -> KnownTrash {
        KnownTrash::on_drive(&self.top, &self.trash)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.trash.join("files").join(name)
    }

    fn info(&self, name: &str) -> PathBuf {
        self.trash.join("info").join(format!("{name}.trashinfo"))
    }

    fn trashed(&self, name: &str, original: &str) -> TrashedItem {
        fs::write(
            self.info(name),
            format!("[Trash Info]\nPath={original}\nDeletionDate=2026-11-22T10:00:00\n"),
        )
        .unwrap();
        self.item(name)
    }

    fn item(&self, name: &str) -> TrashedItem {
        TrashedItem {
            trash: self.trash.clone(),
            name: name.into(),
            item: Fingerprint::read(&self.file(name)).unwrap().item(),
        }
    }

    fn listing(&self) -> Vec<String> {
        let mut names: Vec<String> = ["files", "info"]
            .iter()
            .flat_map(|part| fs::read_dir(self.trash.join(part)).unwrap())
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

fn request(kind: JobKind, trashed: Vec<TrashedItem>) -> Request {
    Request {
        kind,
        sources: trashed.iter().map(TrashedItem::path).collect(),
        into: None,
        window: None,
        on_clash: None,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed,
        permissions: None,
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    }
}

fn restored(drive: &Drive, request: Request, answer: Option<Answer>) -> Vec<Note> {
    let (work, mut noted, _owner) = work(request, answer);
    restoring::restore_all(&work, |_: &Path| Some(drive.known())).unwrap();
    notes(&mut noted)
}

fn notes(noted: &mut tokio::sync::mpsc::UnboundedReceiver<(JobId, Note)>) -> Vec<Note> {
    let mut notes = Vec::new();
    while let Ok((_, note)) = noted.try_recv() {
        notes.push(note);
    }
    notes
}

#[test]
fn each_restored_clash_follows_its_own_answer() {
    let scratch = Scratch::new("restore-each");
    let drive = Drive::new(&scratch, "stick");
    fs::write(drive.top.join("x.txt"), "x newer").unwrap();
    fs::write(drive.top.join("y.txt"), "y newer").unwrap();
    fs::write(drive.file("x.txt"), "x older").unwrap();
    fs::write(drive.file("y.txt"), "y older").unwrap();
    let items = vec![
        drive.trashed("x.txt", "x.txt"),
        drive.trashed("y.txt", "y.txt"),
    ];

    let notes = restored(
        &drive,
        request(JobKind::Restore, items),
        Some(Answer::Each(vec![ClashAnswer::KeepBoth, ClashAnswer::Skip])),
    );

    assert!(
        notes
            .iter()
            .any(|note| matches!(note, Note::Asking { clashes: 2, .. }))
    );
    assert_eq!(
        fs::read_to_string(drive.top.join("x 2.txt")).unwrap(),
        "x older"
    );
    assert_eq!(
        fs::read_to_string(drive.top.join("y.txt")).unwrap(),
        "y newer"
    );
    assert!(!drive.top.join("y 2.txt").exists());
    assert_eq!(drive.listing(), ["y.txt", "y.txt.trashinfo"]);
}

#[test]
fn a_restore_makes_the_missing_folder_again_and_forgets_the_info() {
    let scratch = Scratch::new("restore-parent");
    let drive = Drive::new(&scratch, "stick");
    fs::write(drive.file("a.txt"), "hello").unwrap();
    let item = drive.trashed("a.txt", "docs/deep/a.txt");

    let notes = restored(&drive, request(JobKind::Restore, vec![item]), None);

    assert!(problems(&notes).is_empty(), "{notes:?}");
    assert_eq!(
        fs::read_to_string(drive.top.join("docs/deep/a.txt")).unwrap(),
        "hello"
    );
    assert!(drive.listing().is_empty());
}

#[test]
fn a_restore_onto_a_taken_name_asks_once_and_keeps_both() {
    let scratch = Scratch::new("restore-clash");
    let drive = Drive::new(&scratch, "stick");
    fs::write(drive.top.join("a.txt"), "newer").unwrap();
    fs::write(drive.file("a.txt.2"), "older").unwrap();
    let item = drive.trashed("a.txt.2", "a.txt");

    let notes = restored(
        &drive,
        request(JobKind::Restore, vec![item]),
        Some(Answer::All(ClashAnswer::KeepBoth)),
    );

    assert!(
        notes
            .iter()
            .any(|note| matches!(note, Note::Asking { clashes: 1, .. }))
    );
    assert_eq!(
        fs::read_to_string(drive.top.join("a.txt")).unwrap(),
        "newer"
    );
    assert_eq!(
        fs::read_to_string(drive.top.join("a 2.txt")).unwrap(),
        "older"
    );
    assert!(drive.listing().is_empty());
}

#[test]
fn a_restored_folder_merges_into_the_folder_already_there() {
    let scratch = Scratch::new("restore-merge");
    let drive = Drive::new(&scratch, "stick");
    fs::create_dir_all(drive.top.join("Photos")).unwrap();
    fs::write(drive.top.join("Photos/kept.jpg"), "k").unwrap();
    fs::create_dir_all(drive.file("Photos")).unwrap();
    fs::write(drive.file("Photos/back.jpg"), "b").unwrap();
    let item = drive.trashed("Photos", "Photos");

    let notes = restored(&drive, request(JobKind::Restore, vec![item]), None);

    assert!(problems(&notes).is_empty(), "{notes:?}");
    assert!(drive.top.join("Photos/kept.jpg").exists());
    assert!(drive.top.join("Photos/back.jpg").exists());
    assert!(drive.listing().is_empty());
}

#[test]
fn an_item_replaced_since_the_row_was_read_is_left_alone() {
    let scratch = Scratch::new("restore-changed");
    let drive = Drive::new(&scratch, "stick");
    fs::write(drive.file("a.txt"), "someone else's").unwrap();
    let mut item = drive.trashed("a.txt", "a.txt");
    item.item.inode += 1;

    let notes = restored(&drive, request(JobKind::Restore, vec![item]), None);

    assert_eq!(problems(&notes), [ProblemCode::Changed]);
    assert!(!drive.top.join("a.txt").exists());
    assert_eq!(drive.listing(), ["a.txt", "a.txt.trashinfo"]);
}

#[test]
fn an_item_without_info_is_refused_as_having_no_original() {
    let scratch = Scratch::new("restore-orphan");
    let drive = Drive::new(&scratch, "stick");
    fs::write(drive.file("orphan"), "x").unwrap();
    let item = drive.item("orphan");

    let notes = restored(&drive, request(JobKind::Restore, vec![item]), None);

    assert_eq!(problems(&notes), [ProblemCode::NoOriginal]);
    assert_eq!(drive.listing(), ["orphan"]);
}

#[test]
fn purging_a_folder_removes_a_link_inside_it_but_never_its_target() {
    let scratch = Scratch::new("purge-link");
    let drive = Drive::new(&scratch, "stick");
    let outside = scratch.dir("outside");
    fs::write(outside.join("precious.txt"), "keep me").unwrap();
    fs::create_dir_all(drive.file("Folder")).unwrap();
    symlink(&outside, drive.file("Folder/to-outside")).unwrap();
    symlink(outside.join("precious.txt"), drive.file("Folder/to-file")).unwrap();
    let item = drive.trashed("Folder", "Folder");

    let (work, mut noted, _owner) = work(request(JobKind::Purge, vec![item]), None);
    purging::purge_all(&work, |_: &Path| Some(drive.known())).unwrap();

    assert!(problems(&notes(&mut noted)).is_empty());
    assert!(drive.listing().is_empty());
    assert_eq!(
        fs::read_to_string(outside.join("precious.txt")).unwrap(),
        "keep me"
    );
}

#[test]
fn emptying_one_trash_leaves_the_others_whole() {
    let scratch = Scratch::new("empty-one");
    let emptied = Drive::new(&scratch, "stick");
    let other = Drive::new(&scratch, "disk");
    fs::write(emptied.file("a.txt"), "a").unwrap();
    emptied.trashed("a.txt", "a.txt");
    fs::create_dir_all(emptied.file("orphan folder/inner")).unwrap();
    fs::write(emptied.info("lost"), "[Trash Info]\nPath=lost\n").unwrap();
    written_long_ago(&emptied.info("lost"));
    fs::write(emptied.trash.join("directorysizes"), "").unwrap();
    fs::write(other.file("b.txt"), "b").unwrap();
    other.trashed("b.txt", "b.txt");

    let mut emptying = request(JobKind::Empty, Vec::new());
    emptying.sources = vec![emptied.trash.clone()];
    let (work, mut noted, _owner) = work(emptying, None);
    purging::emptied(&work, &[emptied.known()]).unwrap();

    assert!(problems(&notes(&mut noted)).is_empty());
    assert!(emptied.listing().is_empty());
    assert!(!emptied.trash.join("directorysizes").exists());
    assert_eq!(other.listing(), ["b.txt", "b.txt.trashinfo"]);
}

#[test]
fn a_restore_question_names_the_folder_the_items_go_back_to() {
    let scratch = Scratch::new("restore-into");
    let drive = Drive::new(&scratch, "stick");
    fs::create_dir_all(drive.top.join("docs/a")).unwrap();
    fs::create_dir_all(drive.top.join("docs/b")).unwrap();
    fs::write(drive.top.join("docs/a/x.txt"), "x").unwrap();
    fs::write(drive.top.join("docs/b/y.txt"), "y").unwrap();
    fs::write(drive.file("x.txt"), "x").unwrap();
    fs::write(drive.file("y.txt"), "y").unwrap();
    let one = drive.trashed("x.txt", "docs/a/x.txt");
    let two = drive.trashed("y.txt", "docs/b/y.txt");

    let asked = |items: Vec<TrashedItem>| {
        let notes = restored(
            &drive,
            request(JobKind::Restore, items),
            Some(Answer::All(ClashAnswer::Skip)),
        );
        let rows = notes
            .into_iter()
            .find_map(|note| match note {
                Note::Asking { rows, .. } => Some(rows),
                _ => None,
            })
            .unwrap();
        let mut job = Job::new(JobId(1), request(JobKind::Restore, Vec::new()), None, 0.0);
        job.clash_rows = rows;
        job.row(Instant::now(), None, None)["into"]
            .as_str()
            .unwrap()
            .to_owned()
    };

    assert_eq!(
        asked(vec![one.clone()]),
        drive.top.join("docs/a").to_string_lossy()
    );
    assert_eq!(
        asked(vec![one, two]),
        drive.top.join("docs").to_string_lossy()
    );
}

#[test]
fn a_restore_through_a_link_on_the_drive_stays_in_the_trash() {
    let scratch = Scratch::new("restore-linked");
    let drive = Drive::new(&scratch, "stick");
    let outside = scratch.dir("autostart");
    fs::create_dir_all(drive.top.join("docs")).unwrap();
    symlink(&outside, drive.top.join("evil")).unwrap();
    symlink(&outside, drive.top.join("docs/deeper")).unwrap();
    fs::write(drive.file("x.desktop"), "x").unwrap();
    fs::write(drive.file("y.desktop"), "y").unwrap();
    fs::write(drive.file("fine.txt"), "fine").unwrap();
    let items = vec![
        drive.trashed("x.desktop", "evil/x.desktop"),
        drive.trashed("y.desktop", "docs/deeper/new/y.desktop"),
        drive.trashed("fine.txt", "docs/fine.txt"),
    ];

    let notes = restored(&drive, request(JobKind::Restore, items), None);

    assert_eq!(problems(&notes), [ProblemCode::Linked, ProblemCode::Linked]);
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    assert_eq!(
        fs::read_to_string(drive.top.join("docs/fine.txt")).unwrap(),
        "fine"
    );
    assert_eq!(
        drive.listing(),
        [
            "x.desktop",
            "x.desktop.trashinfo",
            "y.desktop",
            "y.desktop.trashinfo"
        ]
    );
}

#[test]
fn a_restore_follows_links_that_stay_on_the_drive() {
    let scratch = Scratch::new("restore-same-drive-link");
    let drive = Drive::new(&scratch, "stick");
    let outside = scratch.dir("autostart");
    fs::create_dir_all(drive.top.join("Albums/old")).unwrap();
    symlink("Albums", drive.top.join("Music")).unwrap();
    symlink("../../Albums", drive.top.join("Albums/old/again")).unwrap();
    symlink("../autostart", drive.top.join("up")).unwrap();
    fs::write(drive.file("song.ogg"), "song").unwrap();
    fs::write(drive.file("tune.ogg"), "tune").unwrap();
    fs::write(drive.file("x.desktop"), "x").unwrap();
    let items = vec![
        drive.trashed("song.ogg", "Music/new/song.ogg"),
        drive.trashed("tune.ogg", "Albums/old/again/tune.ogg"),
        drive.trashed("x.desktop", "up/x.desktop"),
    ];

    let notes = restored(&drive, request(JobKind::Restore, items), None);

    assert_eq!(problems(&notes), [ProblemCode::Linked]);
    assert_eq!(
        fs::read_to_string(drive.top.join("Albums/new/song.ogg")).unwrap(),
        "song"
    );
    assert_eq!(
        fs::read_to_string(drive.top.join("Albums/tune.ogg")).unwrap(),
        "tune"
    );
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    assert_eq!(drive.listing(), ["x.desktop", "x.desktop.trashinfo"]);
}

const MANY_ITEMS: usize = 2000;
const FEW_DESCRIPTORS: u64 = 64;
const LOW_LIMIT_CHILD: &str = "MARS_TEST_LOW_LIMIT_CHILD";
const CHILD_HALF: &str = "child_half_restoring_thousands_under_64_descriptors";

#[test]
fn restoring_thousands_of_items_keeps_few_descriptors_open() {
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([CHILD_HALF, "--ignored", "--nocapture"])
        .env(LOW_LIMIT_CHILD, "1")
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&child.stdout);
    assert!(child.status.success(), "{output}");
    assert!(output.contains("1 passed"), "{output}");
}

#[test]
#[ignore = "child half of restoring_thousands_of_items_keeps_few_descriptors_open, run by it"]
fn child_half_restoring_thousands_under_64_descriptors() {
    if std::env::var_os(LOW_LIMIT_CHILD).is_none() {
        return;
    }
    let low = rustix::process::Rlimit {
        current: Some(FEW_DESCRIPTORS),
        maximum: Some(FEW_DESCRIPTORS),
    };
    rustix::process::setrlimit(rustix::process::Resource::Nofile, low).unwrap();
    let scratch = Scratch::new("restore-many");
    let drive = Drive::new(&scratch, "stick");
    let items: Vec<TrashedItem> = (0..MANY_ITEMS)
        .map(|number| {
            let name = format!("item-{number}");
            fs::write(drive.file(&name), "x").unwrap();
            drive.trashed(&name, &format!("back/{name}"))
        })
        .collect();

    let notes = restored(&drive, request(JobKind::Restore, items), None);

    assert!(problems(&notes).is_empty(), "{:?}", problems(&notes));
    assert_eq!(
        fs::read_dir(drive.top.join("back")).unwrap().count(),
        MANY_ITEMS
    );
    assert!(drive.listing().is_empty());
}

#[test]
fn a_restore_across_drives_whose_replaced_file_the_trash_refuses_keeps_the_item_trashed() {
    let Some(place) = elsewhere("restore-across-refused") else {
        return;
    };
    let top = place.scratch.0.clone();
    let drive = Drive {
        trash: top.join(".Trash-test"),
        top,
    };
    fs::create_dir_all(drive.trash.join("files")).unwrap();
    fs::create_dir_all(drive.trash.join("info")).unwrap();
    fs::write(drive.file("a.txt"), "restored").unwrap();
    fs::write(place.folder.join("a.txt"), "old").unwrap();
    let original = place.folder.join("a.txt");
    let far = fs::canonicalize(&original).unwrap();
    let item = drive.trashed("a.txt", &far.to_string_lossy());

    let (work, mut noted, _owner) = work(
        request(JobKind::Restore, vec![item]),
        Some(Answer::All(ClashAnswer::Replace)),
    );
    let work = work.trashing_into(unplugged(&place.scratch));
    restoring::restore_all(&work, |_: &Path| Some(KnownTrash::at_home(&drive.trash))).unwrap();
    let notes = notes(&mut noted);

    assert_eq!(problems(&notes), [ProblemCode::NotReplaced], "{notes:?}");
    assert_eq!(fs::read_to_string(&original).unwrap(), "old");
    assert_eq!(names_in(&place.folder), ["a.txt"]);
    assert_eq!(drive.listing(), ["a.txt", "a.txt.trashinfo"]);
    assert_eq!(fs::read_to_string(drive.file("a.txt")).unwrap(), "restored");
}

fn written_long_ago(path: &Path) {
    let hour_ago = SystemTime::now() - Duration::from_hours(1);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(hour_ago)
        .unwrap();
}

#[test]
fn an_item_whose_inode_was_reused_since_the_row_was_read_is_left_alone() {
    let scratch = Scratch::new("restore-reborn");
    let drive = Drive::new(&scratch, "stick");
    fs::write(drive.file("a.txt"), "a newer file on the old inode").unwrap();
    let mut item = drive.trashed("a.txt", "a.txt");
    let Some((seconds, nanos)) = item.item.born else {
        return;
    };
    item.item.born = Some((seconds - 1, nanos));

    let notes = restored(&drive, request(JobKind::Restore, vec![item]), None);

    assert_eq!(problems(&notes), [ProblemCode::Changed]);
    assert!(!drive.top.join("a.txt").exists());
    assert_eq!(drive.listing(), ["a.txt", "a.txt.trashinfo"]);
}

#[test]
fn purging_read_only_folders_of_ones_own_removes_them() {
    let scratch = Scratch::new("purge-read-only");
    let drive = Drive::new(&scratch, "stick");
    fs::create_dir_all(drive.file("mod/locked")).unwrap();
    fs::write(drive.file("mod/a.go"), "a").unwrap();
    fs::write(drive.file("mod/locked/b.go"), "b").unwrap();
    fs::set_permissions(drive.file("mod/locked"), fs::Permissions::from_mode(0o000)).unwrap();
    fs::set_permissions(drive.file("mod"), fs::Permissions::from_mode(0o555)).unwrap();
    let item = drive.trashed("mod", "mod");

    let (work, mut noted, _owner) = work(request(JobKind::Purge, vec![item]), None);
    purging::purge_all(&work, |_: &Path| Some(drive.known())).unwrap();

    assert!(problems(&notes(&mut noted)).is_empty());
    assert!(drive.listing().is_empty());
}

#[test]
fn emptying_keeps_an_info_file_written_just_now_by_a_trash_still_moving_its_item() {
    let scratch = Scratch::new("empty-fresh-info");
    let drive = Drive::new(&scratch, "stick");
    fs::write(drive.info("arriving"), "[Trash Info]\nPath=arriving\n").unwrap();
    fs::write(drive.info("left"), "[Trash Info]\nPath=left\n").unwrap();
    written_long_ago(&drive.info("left"));

    let mut emptying = request(JobKind::Empty, Vec::new());
    emptying.sources = vec![drive.trash.clone()];
    let (work, mut noted, _owner) = work(emptying, None);
    purging::emptied(&work, &[drive.known()]).unwrap();

    assert!(problems(&notes(&mut noted)).is_empty());
    assert_eq!(drive.listing(), ["arriving.trashinfo"]);
}

pub(super) fn temp_folders_journaled(journals: &Path) -> Vec<PathBuf> {
    fs::read_dir(journals)
        .unwrap()
        .flat_map(|entry| {
            fs::read_to_string(entry.unwrap().path())
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(&line).ok())
        .filter_map(|line| line["temp_folder"].as_str().map(PathBuf::from))
        .collect()
}

#[test]
fn a_restore_across_drives_journals_the_folder_it_stages_in_before_staging() {
    let Some(place) = elsewhere("restore-across-journaled") else {
        return;
    };
    let drive = Drive::new(&place.scratch, "drive");
    fs::write(drive.file("a.txt"), "restored").unwrap();
    let far = fs::canonicalize(&place.folder).unwrap();
    let item = drive.trashed("a.txt", &far.join("a.txt").to_string_lossy());
    let journals = place.scratch.dir("journals");

    let (work, _noted, _owner) = work(request(JobKind::Restore, vec![item]), None);
    let work = work.for_job(Some((journals.clone(), 1.0)), None);
    work.begin_journal();
    restoring::restore_all(&work, |_: &Path| Some(KnownTrash::at_home(&drive.trash))).unwrap();

    assert_eq!(fs::read_to_string(far.join("a.txt")).unwrap(), "restored");
    assert_eq!(temp_folders_journaled(&journals).first(), Some(&far));
}
