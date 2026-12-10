use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use mars_install_proto::Step;
use serde::Serialize;
use tokio::time;

use crate::journal::Phase;

const HOOKS: &str = "/run/mars-install/test-hooks";
const PAUSE: &str = "pause";
const PAUSED: &str = "paused";
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(200);

pub async fn before_step(step: Step) {
    let point = format!("before {}", wire_name(&step));
    if !is_asked(&point) {
        return;
    }
    mark_paused(&point);
    while pause_file().exists() {
        time::sleep(LOOK_AGAIN_AFTER).await;
    }
    unmark_paused_if_marked();
}

pub fn phase_written(phase: Phase) {
    let point = format!("phase {}", wire_name(&phase));
    if !is_asked(&point) {
        return;
    }
    mark_paused(&point);
    while pause_file().exists() {
        thread::sleep(LOOK_AGAIN_AFTER);
    }
    unmark_paused_if_marked();
}

fn wire_name(value: &impl Serialize) -> String {
    serde_json::to_string(value)
        .expect("steps and journal phases serialize as their snake_case names")
        .trim_matches('"')
        .to_owned()
}

fn pause_file() -> PathBuf {
    Path::new(HOOKS).join(PAUSE)
}

fn is_asked(point: &str) -> bool {
    fs::read_to_string(pause_file()).is_ok_and(|asked| asked.trim() == point)
}

fn mark_paused(point: &str) {
    let paused = Path::new(HOOKS).join(PAUSED);
    if let Err(error) = fs::write(&paused, format!("{point}\n")) {
        panic!("the test hook can't write {}: {error}", paused.display());
    }
}

fn unmark_paused_if_marked() {
    fs::remove_file(Path::new(HOOKS).join(PAUSED)).ok();
}
