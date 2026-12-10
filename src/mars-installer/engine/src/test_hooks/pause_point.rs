use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use mars_install_proto::Step;
use tokio::time;

use crate::journal::Phase;
use crate::wire_name::wire_name;

const HOOKS: &str = "/run/mars-install/test-hooks";
const PAUSE: &str = "pause";
const PAUSED: &str = "paused";
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(200);

pub async fn before_step(step: Step) {
    pause_if_asked(&format!("before {}", wire_name(&step))).await;
}

pub async fn phase_written(phase: Phase) {
    pause_if_asked(&format!("phase {}", wire_name(&phase))).await;
}

async fn pause_if_asked(point: &str) {
    if !is_asked(point).await {
        return;
    }
    mark_paused(point).await;
    while tokio::fs::try_exists(pause_file()).await.unwrap_or(true) {
        time::sleep(LOOK_AGAIN_AFTER).await;
    }
    unmark_paused_if_marked().await;
}

fn pause_file() -> PathBuf {
    Path::new(HOOKS).join(PAUSE)
}

async fn is_asked(point: &str) -> bool {
    tokio::fs::read_to_string(pause_file())
        .await
        .is_ok_and(|asked| asked.trim() == point)
}

async fn mark_paused(point: &str) {
    let paused = Path::new(HOOKS).join(PAUSED);
    if let Err(error) = tokio::fs::write(&paused, format!("{point}\n")).await {
        panic!("the test hook can't write {}: {error}", paused.display());
    }
}

async fn unmark_paused_if_marked() {
    tokio::fs::remove_file(Path::new(HOOKS).join(PAUSED))
        .await
        .ok();
}
