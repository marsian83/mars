use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::Instant;

use super::events::EventId;

const PW_PLAY: &str = "pw-play";
const MEDIA_ROLE: &str = "Notification";
pub const SYSTEM_SOUND_PROPERTY: &str = "mars.system-sound";
const REPEAT_DROPPED_WITHIN: Duration = Duration::from_millis(150);
const MOST_PLAYING_AT_ONCE: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Heard {
    Event(EventId),
    File(PathBuf),
}

#[derive(Default)]
pub(super) struct Player {
    pub playing: JoinSet<()>,
    preview: Option<AbortHandle>,
    last_heard: HashMap<Heard, Instant>,
}

impl Player {
    pub(super) fn play(&mut self, heard: Heard, file: &Path, volume: f64) {
        let now = Instant::now();
        let repeated = self
            .last_heard
            .get(&heard)
            .is_some_and(|at| now.duration_since(*at) < REPEAT_DROPPED_WITHIN);
        self.last_heard
            .retain(|_, at| now.duration_since(*at) < REPEAT_DROPPED_WITHIN);
        self.last_heard.insert(heard, now);
        if repeated || self.playing.len() >= MOST_PLAYING_AT_ONCE {
            return;
        }
        self.started(file, volume);
    }

    pub(super) fn preview(&mut self, file: &Path, volume: f64) {
        if let Some(previous) = self.preview.take() {
            previous.abort();
        }
        self.preview = self.started(file, volume);
    }

    fn started(&mut self, file: &Path, volume: f64) -> Option<AbortHandle> {
        let spawned = Command::new(PW_PLAY)
            .arg("--media-role")
            .arg(MEDIA_ROLE)
            .arg("--properties")
            .arg(stream_properties())
            .arg("--volume")
            .arg(format!("{:.3}", volume.clamp(0.0, 1.0)))
            .arg(file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(error) => {
                log::warn!("{PW_PLAY} {}: {error}", file.display());
                return None;
            }
        };
        let shown = file.display().to_string();
        Some(self.playing.spawn(async move {
            match child.wait().await {
                Ok(status) if !status.success() => log::info!("{PW_PLAY} {shown}: {status}"),
                Ok(_) => {}
                Err(error) => log::warn!("{PW_PLAY} {shown}: {error}"),
            }
        }))
    }
}

fn stream_properties() -> String {
    format!("{{ state.restore-props = false {SYSTEM_SOUND_PROPERTY} = true }}")
}
