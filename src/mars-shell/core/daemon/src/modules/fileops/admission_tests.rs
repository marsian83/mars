use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::admission::{self, StuckTops};
use super::commands;
use super::job::{JobKind, Request};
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
        std::thread::sleep(FILE_SYSTEM_LIMIT + Duration::from_millis(500));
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
