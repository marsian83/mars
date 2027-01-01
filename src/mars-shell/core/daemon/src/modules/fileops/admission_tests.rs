use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use super::admission::{self, StuckTops};
use super::archive_edit_tests::{self, Run};
use super::commands;
use super::job::{JobKind, ProblemCode, Request};
use super::mounts::FILE_SYSTEM_LIMIT;
use super::tests::Scratch;
use super::undo_tests;
use mars_core_testkit::DeadMount;

fn empty_one(trash: PathBuf) -> Request {
    Request {
        kind: JobKind::Empty,
        sources: vec![trash],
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

#[tokio::test]
async fn a_dead_mount_holds_one_check_however_often_its_trash_is_asked_for() {
    let scratch = Scratch::new("admit-dead");
    let Ok(mount) = DeadMount::new(&scratch.0.join("mount")) else {
        eprintln!("no FUSE here, skipped");
        return;
    };
    let uid = rustix::process::getuid().as_raw();
    let request = empty_one(mount.path.join(format!(".Trash-{uid}")));
    let mut stuck = StuckTops::default();

    let first = stuck.admission(request.clone()).unwrap().await;
    assert_eq!(first.verdict.unwrap_err().code, "unavailable");
    let hung = first.hung.unwrap();
    assert_eq!(
        hung.tops,
        [fs::canonicalize(&scratch.0).unwrap().join("mount")]
    );
    stuck.hung(&hung.tops);
    let asked_again = Instant::now();
    let again = stuck.admission(request.clone());

    assert!(asked_again.elapsed() < Duration::from_secs(1));
    assert_eq!(again.err().map(|refused| refused.code), Some("unavailable"));
    assert_eq!(mount.stuck_threads(), 1);
    assert_eq!(mount.stuck_after_leaving(), 0);
    let (verdict, _, _) = hung.check.await.unwrap();
    assert!(verdict.is_err());
    stuck.answered(&hung.tops);
    assert!(stuck.admission(request).is_ok());
}

#[test]
fn a_new_folder_on_a_mount_that_hasnt_answered_is_refused_without_a_thread() {
    let scratch = Scratch::new("admit-dead-new-folder");
    let Ok(mount) = DeadMount::new(&scratch.0.join("mount")) else {
        eprintln!("no FUSE here, skipped");
        return;
    };
    let args = serde_json::json!({"folder": mount.path.join("Photos"), "name": "New"});
    let places = commands::making_places(&args);
    let mut stuck = StuckTops::default();
    assert!(!stuck.waits_on(&places));

    stuck.hung(&admission::stallable_tops_of(&places));

    assert!(stuck.waits_on(&places));
    assert_eq!(mount.stuck_threads(), 0);
    assert_eq!(mount.stuck_after_leaving(), 0);
}

#[tokio::test]
async fn a_slow_check_on_local_places_is_waited_for_past_the_limit() {
    let scratch = Scratch::new("admit-slow-local");
    let check = tokio::task::spawn_blocking(|| {
        thread::sleep(FILE_SYSTEM_LIMIT + Duration::from_millis(500));
        "answered"
    });

    let answered = admission::answered_unless_stalled(check, [&scratch.0]).await;

    assert_eq!(answered.ok().map(Result::unwrap), Some("answered"));
}

#[tokio::test]
async fn a_retry_drops_the_sources_that_are_gone_and_keeps_those_it_cannot_look_at() {
    if rustix::process::getuid().is_root() {
        return;
    }
    let scratch = Scratch::new("admit-retry");
    let (closed, open) = (scratch.dir("closed"), scratch.dir("open"));
    let (unreadable, there) = (closed.join("a.txt"), open.join("b.txt"));
    fs::write(&unreadable, "a").unwrap();
    fs::write(&there, "b").unwrap();
    let sources = vec![open.join("gone.txt"), unreadable.clone(), there.clone()];
    for kind in [JobKind::Trash, JobKind::Delete, JobKind::Move] {
        let into = (kind == JobKind::Move).then_some(open.as_path());
        let mut request = undo_tests::request(kind, sources.clone(), into);
        request.retrying = true;
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o400)).unwrap();

        let admitted = StuckTops::default().admission(request).unwrap().await;

        fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(admitted.verdict.is_ok(), "{kind:?}");
        assert_eq!(
            admitted.request.sources,
            [unreadable.clone(), there.clone()],
            "{kind:?}"
        );
    }
}

#[tokio::test]
async fn a_retry_drops_the_sources_whose_folder_is_a_file_now_and_runs_the_rest() {
    let scratch = Scratch::new("admit-retry-folder-is-file");
    let open = scratch.dir("open");
    let was_folder = scratch.join("was-folder");
    fs::write(&was_folder, "a file now").unwrap();
    let there = open.join("b.txt");
    fs::write(&there, "b").unwrap();
    let sources = [was_folder.join("a.txt"), there.clone()];
    for kind in [
        JobKind::Trash,
        JobKind::Delete,
        JobKind::Move,
        JobKind::Link,
        JobKind::Copy,
        JobKind::Duplicate,
    ] {
        let takes_a_folder = matches!(kind, JobKind::Move | JobKind::Link | JobKind::Copy);
        let into = takes_a_folder.then_some(open.as_path());
        for (asked_for, left) in [(&sources[..], &sources[1..]), (&sources[..1], &[])] {
            let mut request = undo_tests::request(kind, asked_for.to_vec(), into);
            request.retrying = true;

            let admitted = StuckTops::default().admission(request).unwrap().await;

            assert!(
                admitted.verdict.is_ok(),
                "{kind:?} {:?}",
                admitted.verdict.err()
            );
            assert_eq!(admitted.request.kind, kind);
            assert_eq!(admitted.request.sources, left, "{kind:?}");
        }
    }
}

#[tokio::test]
async fn a_compress_retried_after_its_folder_became_a_file_has_nothing_left_and_isnt_refused() {
    let scratch = Scratch::new("admit-retry-compress");
    let was_folder = scratch.join("was-folder");
    fs::write(&was_folder, "a file now").unwrap();
    let sources = ["a.txt", "b.txt"].map(|name| was_folder.join(name));
    let mut request = undo_tests::request(JobKind::Compress, sources.to_vec(), None);
    request.retrying = true;

    let admitted = StuckTops::default().admission(request).unwrap().await;

    assert!(admitted.verdict.is_ok(), "{:?}", admitted.verdict.err());
    assert!(admitted.request.sources.is_empty());
}

#[tokio::test]
async fn a_retry_never_edits_an_archive_that_took_the_name_of_a_chosen_items_folder() {
    let scratch = Scratch::new("admit-retry-folder-is-archive");
    let archive = archive_edit_tests::packed(&scratch, "Photos.zip", &[("a.txt", "theirs")]);
    let there = scratch.dir("open").join("b.txt");
    fs::write(&there, "b").unwrap();
    for sources in [
        vec![archive.join("a.txt")],
        vec![archive.join("a.txt"), there],
    ] {
        let mut request = undo_tests::request(JobKind::Trash, sources.clone(), None);
        request.retrying = true;

        let admitted = StuckTops::default().admission(request).unwrap().await;

        assert!(admitted.verdict.is_ok(), "{:?}", admitted.verdict.err());
        assert_eq!(admitted.request.kind, JobKind::Trash);
        assert_eq!(admitted.request.sources, sources[1..]);
    }
}

#[tokio::test]
async fn an_extract_retry_keeps_the_items_inside_its_archive() {
    let scratch = Scratch::new("admit-retry-extract");
    let archive = archive_edit_tests::packed(&scratch, "a.zip", &[("a.txt", "a")]);
    let inside = archive.join("a.txt");
    let into = scratch.dir("into");
    let mut request =
        undo_tests::request(JobKind::Extract, vec![inside.clone()], Some(into.as_path()));
    request.retrying = true;

    let admitted = StuckTops::default().admission(request).unwrap().await;

    assert!(admitted.verdict.is_ok(), "{:?}", admitted.verdict.err());
    assert_eq!(admitted.request.sources, [inside]);
}

#[tokio::test]
async fn a_retry_into_an_archive_names_the_source_it_cannot_look_at_and_adds_the_rest() {
    if rustix::process::getuid().is_root() {
        return;
    }
    let scratch = Scratch::new("admit-retry-archive");
    let archive = archive_edit_tests::packed(&scratch, "a.zip", &[("a.txt", "a")]);
    let (closed, open) = (scratch.dir("closed"), scratch.dir("open"));
    let (unreadable, there) = (closed.join("c.txt"), open.join("b.txt"));
    fs::write(&unreadable, "c").unwrap();
    fs::write(&there, "b").unwrap();
    let sources = vec![unreadable.clone(), there];
    let asked = undo_tests::request(JobKind::Copy, sources, Some(&archive));
    let mut request = StuckTops::default().admission(asked).unwrap().await.request;
    assert_eq!(request.kind, JobKind::ArchiveEdit);
    request.retrying = true;
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o400)).unwrap();

    let admitted = StuckTops::default().admission(request).unwrap().await;
    assert!(admitted.verdict.is_ok(), "{:?}", admitted.verdict.err());
    let notes = thread::spawn(|| archive_edit_tests::ran(admitted.request, Run::plain()))
        .join()
        .unwrap();

    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        undo_tests::problems(&notes),
        [(ProblemCode::Denied, unreadable)]
    );
    assert_eq!(archive_edit_tests::names(&archive), ["a.txt", "b.txt"]);
}
