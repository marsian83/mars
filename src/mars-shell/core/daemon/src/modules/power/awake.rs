use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use crate::hub::Hub;
use crate::util::idle_inhibitor::IdleInhibitor;
use crate::util::xdg;

const WHY: &str = "Stay Awake is on";
const RECHECK_EVERY: Duration = Duration::from_mins(1);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ends {
    WhenTurnedOff,
    At(u64),
}

pub(super) struct Awake {
    ends: Option<Ends>,
    held: Option<IdleInhibitor>,
}

impl Awake {
    pub(super) const fn off() -> Awake {
        Awake {
            ends: None,
            held: None,
        }
    }

    pub(super) async fn restore(hub: &Hub, now_s: u64) -> Awake {
        let mut awake = Awake::off();
        let saved = tokio::task::spawn_blocking(load).await.ok().flatten();
        if let Some(ends) = saved.filter(|ends| !has_ended(*ends, now_s))
            && let Err(error) = awake.turn_on(hub, ends).await
        {
            log::warn!("power: Stay Awake not restored: {error}");
        }
        awake
    }

    pub(super) async fn turn_on(&mut self, hub: &Hub, ends: Ends) -> zbus::Result<()> {
        if self.held.is_none() {
            self.held = Some(IdleInhibitor::take(hub, WHY).await?);
        }
        self.ends = Some(ends);
        save(Some(ends)).await;
        Ok(())
    }

    pub(super) async fn turn_off(&mut self) {
        self.held = None;
        self.ends = None;
        save(None).await;
    }

    pub(super) async fn end_if_due(&mut self, now_s: u64) -> bool {
        if !self.ends.is_some_and(|ends| has_ended(ends, now_s)) {
            return false;
        }
        self.turn_off().await;
        true
    }

    pub(super) fn next_check(&self, now_s: u64) -> Option<Instant> {
        let Some(Ends::At(at)) = self.ends else {
            return None;
        };
        let left = Duration::from_secs(at.saturating_sub(now_s));
        Some(Instant::now() + left.min(RECHECK_EVERY))
    }

    pub(super) fn topic(&self) -> Value {
        match self.ends {
            None => json!({"on": false, "until": null}),
            Some(Ends::WhenTurnedOff) => json!({"on": true, "until": null}),
            Some(Ends::At(at)) => json!({"on": true, "until": at}),
        }
    }
}

const fn has_ended(ends: Ends, now_s: u64) -> bool {
    matches!(ends, Ends::At(at) if at <= now_s)
}

fn path() -> PathBuf {
    xdg::runtime().join("power-awake.json")
}

fn load() -> Option<Ends> {
    let saved: Value = serde_json::from_slice(&fs::read(path()).ok()?).ok()?;
    Some(match saved.get("until").and_then(Value::as_u64) {
        Some(at) => Ends::At(at),
        None => Ends::WhenTurnedOff,
    })
}

async fn save(ends: Option<Ends>) {
    let written = tokio::task::spawn_blocking(move || write(ends)).await;
    if let Ok(Err(error)) = written {
        log::warn!("power: saving Stay Awake to {}: {error}", path().display());
    }
}

fn write(ends: Option<Ends>) -> io::Result<()> {
    let path = path();
    let saved = match ends {
        None => return fs::remove_file(&path).or_else(missing_is_fine),
        Some(Ends::WhenTurnedOff) => json!({}),
        Some(Ends::At(at)) => json!({ "until": at }),
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, saved.to_string())?;
    fs::rename(&tmp, &path)
}

fn missing_is_fine(error: io::Error) -> io::Result<()> {
    if error.kind() == io::ErrorKind::NotFound {
        Ok(())
    } else {
        Err(error)
    }
}
