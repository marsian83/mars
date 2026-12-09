use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process;
use std::time::Duration;

use tokio::time;

use super::*;

const FAKES: [(&str, &str); 6] = [
    (
        "writes",
        r#"printf map > "$2"
printf '{"model": "%s", "verdict": "ready", "seconds": 0.1}' "$(basename "$5" .onnx)" > "$3""#,
    ),
    (
        "fails",
        r#"printf half > "$2"
exit 1"#,
    ),
    (
        "hangs",
        r#"printf half > "$2"
exec sleep 30"#,
    ),
    ("writes-no-facts", r#"printf map > "$2""#),
    (
        "is-killed",
        r#"printf half > "$2"
kill -9 $$"#,
    ),
    (
        "outlives-its-original",
        r#"rm "$1"
exec "$(dirname "$0")/writes" "$@""#,
    ),
];
const LONGEST_WAIT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(10);

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

impl Scratch {
    fn new(test: &str) -> Scratch {
        let folder = env::temp_dir().join(format!("mars-depth-maps-{}-{test}", process::id()));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(folder.join("wallpaper")).unwrap();
        for (name, body) in FAKES {
            let program = folder.join(name);
            fs::write(&program, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        }
        Scratch(folder)
    }

    fn wallpapers(&self) -> PathBuf {
        self.0.join("wallpaper")
    }

    fn fake(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn original(&self, stamp: &str) -> PathBuf {
        let original = self.wallpapers().join(format!("{stamp}-original.png"));
        fs::write(&original, "").unwrap();
        original
    }

    fn depth_maps(&self, fake: &str) -> DepthMaps {
        let mut maps = DepthMaps {
            program: self.fake(fake),
            folder: self.wallpapers(),
            ..DepthMaps::new(Some(self.0.join("small.onnx")))
        };
        maps.model_seen(Some(ModelState::Ready));
        maps
    }

    fn left(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.wallpapers())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn facts_model(&self, stamp: &str) -> String {
        let facts = fs::read(self.wallpapers().join(format!("{stamp}-depth.json"))).unwrap();
        let facts: DepthFacts = serde_json::from_slice(&facts).unwrap();
        facts.model
    }
}

async fn finished(maps: &mut DepthMaps) {
    time::timeout(LONGEST_WAIT, maps.next_finished())
        .await
        .unwrap();
}

async fn joined(maps: &mut DepthMaps) -> Ran {
    time::timeout(LONGEST_WAIT, maps.runs.join_next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}

async fn appeared(file: &Path) -> bool {
    let waited = time::timeout(LONGEST_WAIT, async {
        while !file.exists() {
            time::sleep(POLL).await;
        }
    });
    waited.await.is_ok()
}

fn first_part_of(scratch: &Scratch, original: &Path) -> PathBuf {
    DepthFiles::of(original, &scratch.wallpapers())
        .unwrap()
        .parts(1)
        .map
}

fn failed_for(maps: &DepthMaps) -> Option<PathBuf> {
    maps.failed_for.borrow().clone()
}

#[tokio::test]
async fn a_run_renames_the_map_and_its_facts_into_place() {
    let scratch = Scratch::new("made");
    let mut maps = scratch.depth_maps("writes");
    let original = scratch.original("1");
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    finished(&mut maps).await;
    assert_eq!(
        scratch.left(),
        ["1-depth.json", "1-depth.png", "1-original.png"]
    );
    assert_eq!(scratch.facts_model("1"), "small");
    assert!(maps.running.is_none());
}

#[tokio::test]
async fn no_run_starts_while_a_set_is_applying() {
    let scratch = Scratch::new("queue");
    let mut maps = scratch.depth_maps("writes");
    let original = scratch.original("1");
    maps.caught_up_to(Some(&original), Busy::Working).await;
    assert!(maps.running.is_none());
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    assert!(maps.running.is_some());
    finished(&mut maps).await;
}

#[tokio::test]
async fn a_new_picture_stops_the_run_for_the_old_one_and_leaves_none_of_its_parts() {
    let scratch = Scratch::new("superseded");
    let mut maps = scratch.depth_maps("hangs");
    let old = scratch.original("1");
    let new = scratch.original("2");
    maps.caught_up_to(Some(&old), Busy::Idle).await;
    assert!(appeared(&first_part_of(&scratch, &old)).await);
    maps.program = scratch.fake("writes");
    maps.caught_up_to(Some(&new), Busy::Idle).await;
    finished(&mut maps).await;
    finished(&mut maps).await;
    assert_eq!(
        scratch.left(),
        [
            "1-original.png",
            "2-depth.json",
            "2-depth.png",
            "2-original.png"
        ]
    );
    assert_eq!(failed_for(&maps), None);
}

#[tokio::test]
async fn the_run_follows_a_trial_and_goes_back_to_the_saved_picture_when_it_ends() {
    let scratch = Scratch::new("trial");
    let mut maps = scratch.depth_maps("hangs");
    let saved = scratch.original("1");
    let tried = scratch.original("2");
    let files = SettingsFiles {
        saved: scratch.0.join("settings.toml"),
        trial: scratch.0.join("trial-settings.toml"),
    };
    let naming = |original: &Path| {
        format!(
            "[wallpaper]\noriginal = {:?}\n",
            original.display().to_string()
        )
    };
    fs::write(&files.saved, naming(&saved)).unwrap();
    fs::write(&files.trial, naming(&tried)).unwrap();
    maps.caught_up(&files, Busy::Idle).await;
    assert!(appeared(&first_part_of(&scratch, &tried)).await);
    maps.program = scratch.fake("writes");
    fs::remove_file(&files.trial).unwrap();
    maps.caught_up(&files, Busy::Idle).await;
    finished(&mut maps).await;
    finished(&mut maps).await;
    assert_eq!(
        scratch.left(),
        [
            "1-depth.json",
            "1-depth.png",
            "1-original.png",
            "2-original.png"
        ]
    );
}

#[tokio::test]
async fn switching_off_stops_the_run_and_leaves_no_parts() {
    let scratch = Scratch::new("off");
    let mut maps = scratch.depth_maps("hangs");
    let original = scratch.original("1");
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    assert!(appeared(&first_part_of(&scratch, &original)).await);
    maps.model_seen(Some(ModelState::Off));
    finished(&mut maps).await;
    assert_eq!(scratch.left(), ["1-original.png"]);
    assert!(maps.running.is_none());
}

#[tokio::test]
async fn a_failure_is_remembered_until_the_depth_topic_changes() {
    let scratch = Scratch::new("failed");
    let mut maps = scratch.depth_maps("fails");
    let original = scratch.original("1");
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    finished(&mut maps).await;
    assert_eq!(failed_for(&maps), Some(original.clone()));
    assert_eq!(scratch.left(), ["1-original.png"]);
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    assert!(maps.running.is_none());
    maps.model_seen(Some(ModelState::Ready));
    assert_eq!(failed_for(&maps), None);
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    assert!(maps.running.is_some());
    finished(&mut maps).await;
    assert_eq!(failed_for(&maps), Some(original));
}

#[tokio::test]
async fn a_run_that_ended_after_it_was_replaced_is_not_taken_for_the_current_one() {
    let scratch = Scratch::new("stale");
    let mut maps = scratch.depth_maps("fails");
    let old = scratch.original("1");
    let new = scratch.original("2");
    maps.caught_up_to(Some(&old), Busy::Idle).await;
    let ended = joined(&mut maps).await;
    maps.program = scratch.fake("hangs");
    maps.caught_up_to(Some(&new), Busy::Idle).await;
    maps.finished(ended);
    assert_eq!(failed_for(&maps), None);
    let running = maps.running.as_ref().unwrap();
    assert_eq!(
        (running.number, running.original.as_path()),
        (2, new.as_path())
    );
    maps.model_seen(Some(ModelState::Off));
    finished(&mut maps).await;
}

#[tokio::test]
async fn facts_without_their_map_are_removed_and_made_again() {
    let scratch = Scratch::new("broken");
    let mut maps = scratch.depth_maps("writes");
    let original = scratch.original("1");
    let flat = r#"{"model": "small", "verdict": "flat", "seconds": 0.1}"#;
    fs::write(scratch.wallpapers().join("1-depth.json"), flat).unwrap();
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    finished(&mut maps).await;
    let facts = fs::read_to_string(scratch.wallpapers().join("1-depth.json")).unwrap();
    assert!(facts.contains("ready"));
    assert!(scratch.wallpapers().join("1-depth.png").exists());
}

#[tokio::test]
async fn unreadable_facts_are_made_again() {
    let scratch = Scratch::new("unreadable");
    let mut maps = scratch.depth_maps("writes");
    let original = scratch.original("1");
    fs::write(scratch.wallpapers().join("1-depth.json"), "{").unwrap();
    fs::write(scratch.wallpapers().join("1-depth.png"), "old").unwrap();
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    assert!(maps.running.is_some());
    finished(&mut maps).await;
    assert_eq!(scratch.facts_model("1"), "small");
}

#[tokio::test]
async fn facts_from_another_model_are_made_again() {
    let scratch = Scratch::new("other-model");
    let mut maps = scratch.depth_maps("writes");
    let original = scratch.original("1");
    let other = r#"{"model": "large", "verdict": "flat", "seconds": 0.1}"#;
    fs::write(scratch.wallpapers().join("1-depth.json"), other).unwrap();
    fs::write(scratch.wallpapers().join("1-depth.png"), "old").unwrap();
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    assert!(maps.running.is_some());
    finished(&mut maps).await;
    assert_eq!(scratch.facts_model("1"), "small");
}

#[tokio::test]
async fn a_run_that_exits_without_facts_fails_and_leaves_no_parts() {
    let scratch = Scratch::new("no-facts");
    let mut maps = scratch.depth_maps("writes-no-facts");
    let original = scratch.original("1");
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    finished(&mut maps).await;
    assert_eq!(failed_for(&maps), Some(original));
    assert_eq!(scratch.left(), ["1-original.png"]);
}

#[tokio::test]
async fn a_killed_run_is_not_remembered_as_failed() {
    let scratch = Scratch::new("killed");
    let mut maps = scratch.depth_maps("is-killed");
    let original = scratch.original("1");
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    finished(&mut maps).await;
    assert_eq!(failed_for(&maps), None);
    assert_eq!(scratch.left(), ["1-original.png"]);
    assert!(maps.running.is_none());
}

#[tokio::test]
async fn a_run_whose_original_was_deleted_leaves_no_depth_files() {
    let scratch = Scratch::new("orphan");
    let mut maps = scratch.depth_maps("outlives-its-original");
    let original = scratch.original("1");
    maps.caught_up_to(Some(&original), Busy::Idle).await;
    finished(&mut maps).await;
    assert_eq!(scratch.left(), Vec::<String>::new());
    assert_eq!(failed_for(&maps), None);
}
