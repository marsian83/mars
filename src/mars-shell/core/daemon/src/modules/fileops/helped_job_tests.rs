use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::super::props::request::{Recursive, Request as PermissionsRequest};
use super::archive_edits::Edit;
use super::helped_job::{self as helped, Bridge, Started};
use super::job::{Halt, JobId, JobKind, Phase, ProblemCode, Request};
use super::journal::{self, Journal};
use super::manifest::Contents;
use super::mounts;
use super::progress::Progress;
use super::tests::Scratch;
use super::trashed::TrashedItem;
use super::undo::{UndoPlan, Undoable};
use super::work::{End, Note};
use crate::util::fingerprint::Fingerprint;
use crate::util::fingerprint::ItemId;
use crate::util::jobs::StopOnDrop;
use mars_core_testkit::DeadMount;

fn copy_request(source: &Path, into: &Path) -> Request {
    Request {
        kind: JobKind::Copy,
        sources: vec![source.to_path_buf()],
        into: Some(into.to_path_buf()),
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

fn started(
    request: &Request,
    undoing: Option<&UndoPlan>,
    owner: &StopOnDrop,
    progress: &Arc<Progress>,
) -> (Started, UnboundedReceiver<(JobId, Note)>) {
    let (notes, noted) = unbounded_channel();
    let bridge = Bridge {
        id: JobId(7),
        progress: Arc::clone(progress),
        notes,
        stop: owner.flag(),
    };
    (
        helped::start(request, undoing, None, bridge).unwrap(),
        noted,
    )
}

async fn notes_until_ended(
    noted: &mut UnboundedReceiver<(JobId, Note)>,
    limit: Duration,
) -> Vec<Note> {
    let mut notes = Vec::new();
    while let Ok(Some((_, note))) = tokio::time::timeout(limit, noted.recv()).await {
        let ended = matches!(note, Note::Ended(_));
        notes.push(note);
        if ended {
            break;
        }
    }
    notes
}

#[tokio::test]
async fn a_job_in_a_helper_copies_reports_progress_and_ends_like_one_in_a_thread() {
    let scratch = Scratch::new("helped-copy");
    let source = scratch.0.join("a.bin");
    fs::write(&source, vec![7_u8; 3 * 1024 * 1024]).unwrap();
    let into = scratch.dir("into");
    let owner = StopOnDrop::default();
    let progress = Arc::new(Progress::default());
    let (_started, mut noted) = started(&copy_request(&source, &into), None, &owner, &progress);
    let notes = notes_until_ended(&mut noted, Duration::from_secs(10)).await;
    assert!(matches!(
        notes.first(),
        Some(Note::Entered(Phase::Scanning))
    ));
    assert!(
        matches!(notes.last(), Some(Note::Ended(End::Done))),
        "{notes:?}"
    );
    assert!(notes.iter().any(|note| matches!(note, Note::Undoable(_))));
    assert_eq!(fs::read(into.join("a.bin")).unwrap().len(), 3 * 1024 * 1024);
    assert_eq!(progress.snapshot(true).bytes_done, 3 * 1024 * 1024);
}

#[tokio::test]
async fn a_name_that_is_not_utf8_keeps_its_undo_across_the_helper() {
    let scratch = Scratch::new("helped-latin1");
    let name = OsStr::from_bytes(b"caf\xe9.txt");
    let source = scratch.0.join(name);
    fs::write(&source, "bytes").unwrap();
    let into = scratch.dir("into");
    let copied = into.join(name);
    let owner = StopOnDrop::default();
    let progress = Arc::new(Progress::default());
    let (_copying, mut noted) = started(&copy_request(&source, &into), None, &owner, &progress);
    let items: Vec<Undoable> = notes_until_ended(&mut noted, Duration::from_secs(10))
        .await
        .into_iter()
        .filter_map(|note| match note {
            Note::Undoable(item) => Some(item),
            _ => None,
        })
        .collect();
    let shown: Vec<&Path> = items.iter().map(Undoable::shown_path).collect();
    assert_eq!(shown, [copied.as_path()]);
    let plan = UndoPlan {
        undoes: Some(JobKind::Copy),
        items,
    };
    let (_undoing, mut noted) = started(&undo_request(&plan), Some(&plan), &owner, &progress);
    let notes = notes_until_ended(&mut noted, Duration::from_secs(10)).await;
    assert!(
        matches!(notes.last(), Some(Note::Ended(End::Done))),
        "{notes:?}"
    );
    assert!(!copied.exists());
    assert_eq!(fs::read_to_string(&source).unwrap(), "bytes");
}

async fn cancel_kills_the_helper_of(
    mount: &DeadMount,
    request: &Request,
    undoing: Option<&UndoPlan>,
) {
    assert!(helped::wants_helper(request, undoing));
    let owner = StopOnDrop::default();
    let progress = Arc::new(Progress::default());
    let (started, mut noted) = started(request, undoing, &owner, &progress);
    let pid = started.helped.pid();
    let first = tokio::time::timeout(Duration::from_secs(5), noted.recv()).await;
    assert!(
        matches!(first, Ok(Some((_, Note::Entered(_))))),
        "{first:?}"
    );
    assert!(
        tokio::time::timeout(Duration::from_secs(1), noted.recv())
            .await
            .is_err()
    );
    owner.flag().set();
    started.helped.cancel(false);
    let notes = notes_until_ended(&mut noted, Duration::from_secs(6)).await;
    assert!(
        matches!(notes.last(), Some(Note::Ended(End::Halted(Halt::Canceled)))),
        "{notes:?}"
    );
    assert!(notes.iter().any(|note| matches!(note, Note::Problem(_))));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!Path::new(&format!("/proc/{pid}")).exists());
    assert_eq!(mount.stuck_threads(), 0);
}

fn trash_request(kind: JobKind, trash: &Path) -> Request {
    let item = TrashedItem {
        trash: trash.to_path_buf(),
        name: "gone.txt".into(),
        item: ItemId {
            device: 1,
            inode: 2,
            born: None,
        },
    };
    Request {
        kind,
        sources: vec![item.path()],
        into: None,
        window: None,
        on_clash: None,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: vec![item],
        permissions: None,
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    }
}

fn dead_mount(scratch: &Scratch) -> Option<DeadMount> {
    let mount = DeadMount::new(&scratch.0.join("mount")).ok();
    if mount.is_none() {
        eprintln!("no FUSE here, skipped");
    }
    mount
}

#[tokio::test]
async fn a_job_stuck_on_a_dead_mount_is_killed_on_cancel_and_leaves_no_thread() {
    let scratch = Scratch::new("helped-dead");
    let Some(mount) = dead_mount(&scratch) else {
        return;
    };
    let source = scratch.0.join("a.txt");
    fs::write(&source, "hello").unwrap();
    cancel_kills_the_helper_of(&mount, &copy_request(&source, &mount.path), None).await;
}

#[tokio::test]
async fn an_undo_stuck_on_a_dead_mount_is_killed_on_cancel_and_leaves_no_thread() {
    let scratch = Scratch::new("helped-undo-dead");
    let Some(mount) = dead_mount(&scratch) else {
        return;
    };
    let local = scratch.0.join("a.txt");
    fs::write(&local, "hello").unwrap();
    let made = mount.path.join("made.txt");
    let plan = UndoPlan {
        undoes: None,
        items: vec![Undoable::Made {
            path: made.clone(),
            print: Fingerprint::read(&local).unwrap(),
            folder: false,
        }],
    };
    let request = undo_request(&plan);
    cancel_kills_the_helper_of(&mount, &request, Some(&plan)).await;
}

#[tokio::test]
async fn a_permission_change_stuck_on_a_dead_mount_is_killed_on_cancel_and_leaves_no_thread() {
    let scratch = Scratch::new("helped-modes-dead");
    let Some(mount) = dead_mount(&scratch) else {
        return;
    };
    cancel_kills_the_helper_of(&mount, &permissions_request(&mount.path), None).await;
}

#[tokio::test]
async fn restore_and_purge_of_a_trash_left_on_a_dead_mount_are_killed_on_cancel_and_an_empty_skips_it()
 {
    let scratch = Scratch::new("helped-trash-dead");
    let Some(mount) = dead_mount(&scratch) else {
        return;
    };
    let trash = mount.path.join("Trash");
    for kind in [JobKind::Restore, JobKind::Purge] {
        cancel_kills_the_helper_of(&mount, &trash_request(kind, &trash), None).await;
    }
    let mut empty = trash_request(JobKind::Empty, &trash);
    empty.trashed.clear();
    empty.sources = vec![trash];
    assert!(helped::wants_helper(&empty, None));
    let owner = StopOnDrop::default();
    let progress = Arc::new(Progress::default());
    let (started, mut noted) = started(&empty, None, &owner, &progress);
    let pid = started.helped.pid();
    let notes = notes_until_ended(&mut noted, Duration::from_secs(10)).await;
    assert!(
        matches!(notes.last(), Some(Note::Ended(End::Done))),
        "{notes:?}"
    );
    assert!(
        notes
            .iter()
            .any(|note| matches!(note, Note::Problem(problem) if problem.code == ProblemCode::Unavailable)),
        "{notes:?}"
    );
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!Path::new(&format!("/proc/{pid}")).exists());
    assert_eq!(mount.stuck_threads(), 0);
    empty.sources.clear();
    assert!(helped::wants_helper(&empty, None));
}

fn undo_request(plan: &UndoPlan) -> Request {
    Request {
        kind: JobKind::Undo,
        sources: plan
            .items
            .iter()
            .map(|item| item.shown_path().to_path_buf())
            .collect(),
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

fn permissions_request(path: &Path) -> Request {
    Request {
        kind: JobKind::Permissions,
        sources: vec![path.to_path_buf()],
        into: None,
        window: None,
        on_clash: None,
        answered: Vec::new(),
        settled_clashes: Vec::new(),
        retrying: false,
        trashed: Vec::new(),
        permissions: Some(PermissionsRequest {
            paths: vec![path.to_path_buf()],
            change: None,
            group: None,
            recursive: Some(Recursive {
                files_mode: 0o644,
                folders_mode: 0o755,
            }),
        }),
        edits: Vec::new(),
        partly_landed: Vec::new(),
        prints: Vec::new(),
        renaming: None,
        reveal: false,
    }
}

#[test]
fn jobs_on_local_disks_never_want_a_helper_whatever_their_kind() {
    let scratch = Scratch::new("helped-local");
    let folder = scratch.dir("here");
    let file = folder.join("a.txt");
    fs::write(&file, "x").unwrap();
    let plan = UndoPlan {
        undoes: None,
        items: vec![Undoable::Made {
            path: file.clone(),
            print: Fingerprint::read(&file).unwrap(),
            folder: false,
        }],
    };
    assert!(!helped::wants_helper(&undo_request(&plan), Some(&plan)));
    assert!(!helped::wants_helper(&permissions_request(&folder), None));
    for kind in [JobKind::Restore, JobKind::Purge, JobKind::Empty] {
        assert!(!helped::wants_helper(&trash_request(kind, &folder), None));
    }
    assert!(!helped::wants_helper(&copy_request(&file, &folder), None));
}

#[test]
fn an_undo_plan_or_a_permission_change_that_reaches_a_mount_is_helped_even_when_the_request_paths_are_local()
 {
    let scratch = Scratch::new("helped-plan");
    let Some(mount) = dead_mount(&scratch) else {
        return;
    };
    let local = scratch.0.join("a.txt");
    fs::write(&local, "x").unwrap();
    let plan = UndoPlan {
        undoes: Some(JobKind::Move),
        items: vec![Undoable::Placed {
            now_at: local.clone(),
            came_from: mount.path.join("a.txt"),
            print: Fingerprint::read(&local).unwrap(),
            contents: Contents::Unlisted,
            copied_from: None,
        }],
    };
    assert!(helped::wants_helper(&undo_request(&plan), Some(&plan)));
}

#[tokio::test]
async fn a_cut_off_job_on_a_dead_mount_leaves_its_parts_to_a_helper_and_start_does_not_wait() {
    let scratch = Scratch::new("helped-cut-off");
    let Ok(mount) = DeadMount::new(&scratch.0.join("mount")) else {
        eprintln!("no FUSE here, skipped");
        return;
    };
    let journals = scratch.0.join("journal");
    let source = scratch.0.join("a.txt");
    let request = copy_request(&source, &mount.path);
    Journal::begin(&journals, JobId(7), &request, 1.0).unwrap();
    let reading = tokio::task::spawn_blocking(move || journal::cut_off_jobs(&journals));
    let cut = tokio::time::timeout(Duration::from_secs(2), reading)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cut.len(), 1);
    assert_eq!(cut[0].parts_on_mounts, vec![mount.path.clone()]);
    assert_eq!(mount.stuck_threads(), 0);
}

#[tokio::test]
async fn a_helper_removes_a_cut_off_jobs_parts_and_only_those() {
    let scratch = Scratch::new("helped-parts");
    let folder = scratch.dir("into");
    fs::write(folder.join(".a.txt.mars-part-7"), "half").unwrap();
    fs::write(folder.join(".b.txt.mars-part-8"), "other job").unwrap();
    let swept = helped::remove_parts(JobId(7), vec![folder.clone()]).await;
    assert!(swept.answered);
    assert!(swept.problems.is_empty(), "{:?}", swept.problems);
    assert!(!folder.join(".a.txt.mars-part-7").exists());
    assert!(folder.join(".b.txt.mars-part-8").exists());
}

#[test]
fn a_link_into_a_dead_mount_is_stallable_and_finding_out_never_touches_the_mount() {
    let scratch = Scratch::new("helped-link-dead");
    let Some(mount) = dead_mount(&scratch) else {
        return;
    };
    let link = scratch.0.join("to-the-mount");
    symlink(&mount.path, &link).unwrap();
    let asked = link.join("folder/a.txt");
    let (answer, answered) = mpsc::channel();
    thread::spawn(move || answer.send(mounts::stallable_top(&asked)));
    assert_eq!(
        answered.recv_timeout(Duration::from_secs(5)),
        Ok(Some(mount.path.clone()))
    );
    assert_eq!(mount.stuck_threads(), 0);
}

#[tokio::test]
async fn a_sweep_that_breaks_still_ends_with_a_problem_on_each_folder() {
    let folders = vec![Path::new("/a").to_path_buf(), Path::new("/b").to_path_buf()];
    let broken = async { panic!("the sweep broke") };
    let swept = helped::swept_safely(folders.clone(), broken).await;
    assert!(!swept.answered);
    let paths: Vec<_> = swept
        .problems
        .iter()
        .map(|problem| problem.path.clone())
        .collect();
    assert_eq!(paths, folders);
}

#[test]
fn an_archive_edit_whose_sources_are_on_a_mount_runs_in_the_core_that_alone_can_start_its_tools() {
    let scratch = Scratch::new("helped-edit");
    let Some(mount) = dead_mount(&scratch) else {
        return;
    };
    let source = mount.path.join("a.txt");
    let request = Request {
        kind: JobKind::ArchiveEdit,
        edits: vec![Edit::Add {
            sources: vec![source.clone()],
            into: String::new(),
            moving: false,
        }],
        ..copy_request(&source, &scratch.0.join("a.zip"))
    };
    assert!(!helped::wants_helper(&request, None));
}
