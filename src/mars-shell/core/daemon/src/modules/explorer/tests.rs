use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;

use super::file_manager1::{Remote, local_path};
use super::files_offer::{self, FilesOffer, HandOvers, Pasting, Types};
use super::last_folder::{LastFolder, Look};
use super::request::{self, Front, Request};
use super::windows_prefix;
use crate::modules::fileops::mounts::FILE_SYSTEM_LIMIT;
use crate::util::xdg;
use mars_core_testkit::DeadMount;

fn mounts() -> Vec<String> {
    vec![
        "smb-share:server=nas,share=photos".into(),
        "sftp:host=box,user=me".into(),
        "sftp:host=other,port=2222".into(),
    ]
}

#[test]
fn file_uris_decode_to_paths() {
    assert_eq!(
        local_path("file:///t/a%3Bb", &[]).as_deref(),
        Some("/t/a;b")
    );
    assert_eq!(
        local_path("file://localhost/t/a", &[]).as_deref(),
        Some("/t/a")
    );
    assert_eq!(local_path("file://elsewhere/t/a", &[]), None);
    assert_eq!(
        local_path("file:///t/caf%e9", &[]).as_deref(),
        Some("\0/t/caf%E9"),
        "not UTF-8: kept exactly"
    );
    assert_eq!(local_path("http://host/a", &[]), None);
    assert_eq!(local_path("/t/a", &[]), None, "a bus caller sends URIs");
}

#[test]
fn network_uris_map_to_their_mounted_folder() {
    let gvfs = Path::new("/run/user/1/gvfs");
    let mapped = |uri: &str| Remote::of(uri)?.mounted_at(&mounts(), gvfs);
    assert_eq!(
        mapped("smb://NAS/photos/2024/a%20b.jpg"),
        Some(gvfs.join("smb-share:server=nas,share=photos/2024/a b.jpg"))
    );
    assert_eq!(
        mapped("sftp://me@box/home/me"),
        Some(gvfs.join("sftp:host=box,user=me/home/me"))
    );
    assert_eq!(
        mapped("sftp://other:2222/srv"),
        Some(gvfs.join("sftp:host=other,port=2222/srv"))
    );
    assert_eq!(mapped("sftp://x/y"), None, "not mounted");
    assert_eq!(mapped("sftp://you@box/y"), None, "another user's mount");
    assert_eq!(mapped("smb://nas/music/a"), None, "another share");
    assert_eq!(mapped("smb://nas/photos/../../etc"), None);
    assert_eq!(mapped("smb://nas/photos/a%2F..%2Fb"), None);
}

#[test]
fn front_door_words_make_one_request() {
    assert_eq!(
        request::front(&[
            "open",
            "/t",
            "file:///u%20v",
            "--select",
            "/t/a",
            "/t/b",
            "--token",
            "T"
        ]),
        Some(Front::Open(Request {
            folders: vec!["/t".into(), "/u v".into()],
            items: vec!["/t/a".into(), "/t/b".into()],
            properties: Vec::new(),
            token: Some("T".into()),
        }))
    );
    assert_eq!(
        request::front(&["open", "relative", "trash:", "phone://KEY/"]),
        Some(Front::Open(Request {
            folders: vec!["trash:".into(), "phone://KEY/".into()],
            ..Request::default()
        }))
    );
    assert_eq!(
        request::front(&["open"]),
        Some(Front::Open(Request::default()))
    );
    assert_eq!(request::front(&["toggle"]), Some(Front::Toggle));
    assert_eq!(request::front(&["close"]), Some(Front::Close));
    assert_eq!(request::front(&["send"]), None);
}

#[test]
fn items_and_properties_are_paths_only() {
    let cleaned = Request {
        folders: vec!["~/x".into()],
        items: vec!["trash:".into(), "/a".into()],
        properties: vec!["file:///b".into()],
        token: Some(String::new()),
    }
    .cleaned();
    assert_eq!(
        cleaned,
        Request {
            folders: Vec::new(),
            items: vec!["/a".into()],
            properties: vec!["/b".into()],
            token: None,
        }
    );
}

#[tokio::test]
async fn a_last_folder_on_a_dead_mount_opens_home_and_parks_one_thread_for_that_mount_only() {
    let folder =
        std::env::temp_dir().join(format!("mars-core-explorer-dead-{}", std::process::id()));
    let Ok(mount) = DeadMount::new(&folder) else {
        eprintln!("no FUSE here, skipped");
        return;
    };
    let home = xdg::home().to_string_lossy().into_owned();
    let photos: String = mount.path.join("photos").to_string_lossy().into();
    let mut last = LastFolder::new(Some(photos));
    let first = last.look();
    let Look::Checking {
        is_folder: first_check,
        ..
    } = &first
    else {
        panic!("a folder on a mount is checked");
    };
    let first_check = first_check.clone();
    let again = last.look();
    assert!(
        matches!(&again, Look::Checking { is_folder, .. } if is_folder.same_channel(&first_check)),
        "a second press for the same folder waits on its check"
    );
    let asked = Instant::now();
    let (first, again) = tokio::join!(first.folder(), again.folder());
    assert_eq!((first, again), (home.clone(), home.clone()));
    assert!(asked.elapsed() < FILE_SYSTEM_LIMIT + Duration::from_secs(1));

    last.saved = Some(mount.path.join("music").to_string_lossy().into());
    let asked = Instant::now();
    let other = last.look();
    assert!(
        matches!(other, Look::Settled(_)),
        "another folder on the stuck mount"
    );
    assert_eq!(other.folder().await, home);
    assert!(asked.elapsed() < Duration::from_secs(1));

    let local = std::env::temp_dir().to_string_lossy().into_owned();
    last.saved = Some(local.clone());
    let look = last.look();
    assert!(matches!(look, Look::Checking { .. }));
    assert_eq!(look.folder().await, local);

    assert_eq!(mount.stuck_threads(), 1);
    drop(mount);
    std::fs::remove_dir(&folder).ok();
}

#[tokio::test]
async fn a_second_press_for_a_folder_still_being_checked_waits_on_that_same_check() {
    let folder =
        std::env::temp_dir().join(format!("mars-core-explorer-slow-{}", std::process::id()));
    let Ok(mount) = DeadMount::new(&folder) else {
        eprintln!("no FUSE here, skipped");
        return;
    };
    let local = std::env::temp_dir().join(format!(
        "mars-core-explorer-slow-link-{}",
        std::process::id()
    ));
    std::fs::remove_file(&local).ok();
    std::os::unix::fs::symlink(&mount.path, &local).unwrap();
    let mut last = LastFolder::new(Some(local.join("photos").to_string_lossy().into()));
    let (
        Look::Checking {
            is_folder: first, ..
        },
        Look::Checking {
            is_folder: second, ..
        },
    ) = (last.look(), last.look())
    else {
        panic!("a folder on a local mount is checked, and the second press waits for it");
    };
    assert!(first.same_channel(&second), "a second check of one folder");
    drop(mount);
    std::fs::remove_file(&local).ok();
    std::fs::remove_dir(&folder).ok();
}

#[tokio::test]
async fn a_usable_last_folder_or_a_place_opens_as_saved() {
    let folder = std::env::temp_dir();
    let saved = folder.to_string_lossy().into_owned();
    assert_eq!(
        LastFolder::new(Some(saved.clone())).look().folder().await,
        saved
    );
    assert_eq!(
        LastFolder::new(Some("trash:".into())).look().folder().await,
        "trash:"
    );
    let gone = folder.join("mars-core-explorer-no-such-folder");
    assert_eq!(
        LastFolder::new(Some(gone.to_string_lossy().into_owned()))
            .look()
            .folder()
            .await,
        xdg::home().to_string_lossy()
    );
}

#[test]
fn a_leaving_window_process_hands_over_only_a_whole_files_offer() {
    let types = json!({"text/uri-list": "file:///t/a\r\n", "x-special/gnome-copied-files": "cut\nfile:///t/a"});
    assert_eq!(files_offer::leaving(&json!({})).unwrap(), None);
    assert_eq!(
        files_offer::leaving(
            &json!({"offer": {"types": types, "image": "/t/a.png", "mark": "4f2a-9c"}})
        )
        .unwrap(),
        Some(FilesOffer {
            types: serde_json::from_value(types.clone()).unwrap(),
            image: "/t/a.png".into(),
            mark: "4f2a-9c".into(),
        })
    );
    assert_eq!(
        files_offer::leaving(&json!({"offer": {"types": types, "mark": "m"}}))
            .unwrap()
            .unwrap()
            .image,
        ""
    );
    for broken in [
        json!({"offer": {}}),
        json!({"offer": {"types": {}, "mark": "m"}}),
        json!({"offer": {"types": {"text/plain": 1}, "mark": "m"}}),
        json!({"offer": {"types": {"text/html": "<b>a</b>"}, "mark": "m"}}),
        json!({"offer": {"types": {"text/plain": "a", "image/png": "a"}, "mark": "m"}}),
        json!({"offer": {"types": types, "image": "a.png", "mark": "m"}}),
        json!({"offer": {"types": types}}),
        json!({"offer": {"types": types, "mark": ""}}),
        json!({"offer": {"types": types, "mark": "a/b"}}),
        json!({"offer": {"types": types, "mark": "m".repeat(65)}}),
    ] {
        assert_eq!(
            files_offer::leaving(&broken).unwrap_err().code,
            "bad_request",
            "{broken}"
        );
    }
}

#[test]
fn a_paste_of_a_cut_names_its_job_and_files_clipboard_types() {
    let cut = json!({"x-special/gnome-copied-files": "cut\nfile:///t/a"});
    assert_eq!(
        files_offer::pasting(&json!({"job": "7", "types": cut})).unwrap(),
        Pasting {
            job: "7".into(),
            types: serde_json::from_value(cut.clone()).unwrap(),
        }
    );
    for broken in [
        json!({"types": cut}),
        json!({"job": "7"}),
        json!({"job": "7", "types": {}}),
        json!({"job": "7", "types": {"application/octet-stream": "a"}}),
    ] {
        assert_eq!(
            files_offer::pasting(&broken).unwrap_err().code,
            "bad_request",
            "{broken}"
        );
    }
}

#[test]
fn an_older_hand_over_that_finishes_late_is_not_sent() {
    let hand_overs = HandOvers::default();
    let (older, newer) = (hand_overs.next_turn(), hand_overs.next_turn());
    let mut sent = Vec::new();

    assert!(hand_overs.send_unless_overtaken(newer, || sent.push(newer)));
    assert!(!hand_overs.send_unless_overtaken(older, || sent.push(older)));
    let newest = hand_overs.next_turn();
    assert!(hand_overs.send_unless_overtaken(newest, || sent.push(newest)));

    assert_eq!(sent, [newer, newest]);
}

#[tokio::test]
async fn a_picture_on_a_mount_that_may_stall_is_never_looked_at() {
    let folder = std::env::temp_dir().join(format!("mars-core-picture-{}", std::process::id()));
    let Ok(dead) = DeadMount::new(&folder) else {
        eprintln!("no FUSE here, skipped");
        return;
    };
    let offer = FilesOffer {
        types: [("text/uri-list".to_string(), "file:///t/a".to_string())].into(),
        image: dead.path.join("a.png").to_string_lossy().into_owned(),
        mark: "m".into(),
    };

    let started = Instant::now();
    let sent = HandOvers::default().with_safe_picture(offer).await;

    assert_eq!(sent.image, "");
    assert!(started.elapsed() < Duration::from_millis(500));
    assert_eq!(dead.stuck_threads(), 0);
    drop(dead);
    let _gone = std::fs::remove_dir(&folder);
}

#[tokio::test]
async fn two_hand_overs_at_once_on_a_steady_disk_both_keep_their_picture() {
    let folder = std::env::temp_dir().join(format!("mars-core-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let offer = |name: &str| {
        let picture = folder.join(name);
        std::fs::write(&picture, b"png").unwrap();
        FilesOffer {
            types: [("text/uri-list".to_string(), "file:///t/a".to_string())].into(),
            image: picture.to_string_lossy().into_owned(),
            mark: name.replace('.', "-"),
        }
    };
    let (first, second) = (offer("a.png"), offer("b.png"));
    let hand_overs = HandOvers::default();

    for _ in 0..20 {
        let (first_sent, second_sent) = tokio::join!(
            hand_overs.with_safe_picture(first.clone()),
            hand_overs.with_safe_picture(second.clone())
        );

        assert_eq!(first_sent.image, first.image);
        assert_eq!(second_sent.image, second.image);
    }
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_cut_is_used_up_only_when_its_move_ends_done_without_problems() {
    let cut = |name: &str| -> Types {
        [(
            "x-special/gnome-copied-files".to_string(),
            format!("cut\nfile:///t/{name}"),
        )]
        .into()
    };
    let mut pasting: BTreeMap<String, Types> = [
        ("running".to_string(), cut("a")),
        ("done".to_string(), cut("b")),
        ("problems".to_string(), cut("c")),
        ("failed".to_string(), cut("d")),
        ("dismissed".to_string(), cut("e")),
    ]
    .into();
    let jobs = json!([
        {"id": "running", "phase": "running", "problems": [], "ended": null},
        {"id": "done", "phase": "done", "problems": [], "ended": 2.0},
        {"id": "problems", "phase": "done", "problems": [{"path": "/t/c", "code": "x", "msg": "x"}], "ended": 2.0},
        {"id": "failed", "phase": "failed", "problems": [], "ended": 2.0},
    ]);

    assert_eq!(
        files_offer::used_up_cuts(&mut pasting, &jobs),
        vec![cut("b")]
    );
    assert_eq!(pasting.keys().collect::<Vec<_>>(), ["running"]);

    assert_eq!(
        files_offer::used_up_cuts(&mut pasting, &json!(null)),
        Vec::<Types>::new()
    );
    assert!(
        pasting.is_empty(),
        "no jobs topic: nothing left to wait for"
    );
}

#[test]
fn a_window_prefix_must_be_files_pid_dash() {
    for (windows, kept) in [
        (json!({"windows": "files-4127-"}), Some("files-4127-")),
        (json!({"windows": ""}), None),
        (json!({}), None),
    ] {
        assert_eq!(windows_prefix(&windows).unwrap().as_deref(), kept);
    }
    for broken in [
        "files-",
        "files--",
        "files-12",
        "files-1a-",
        "f",
        "picker-1-",
        "files-1-2-",
    ] {
        let refused = windows_prefix(&json!({ "windows": broken })).unwrap_err();
        assert_eq!(refused.code, "bad_request", "{broken}");
    }
}
