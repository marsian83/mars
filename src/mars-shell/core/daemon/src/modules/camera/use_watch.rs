use std::future;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::task;
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::in_use::{Certainty, InUse};
use super::loopback_users;
use super::snapshot::Snapshot;
use crate::util::viewers::{self, Moment, UseBoard};

const SETTLES_AFTER: Duration = Duration::from_millis(400);
const LOOK_EVERY: Duration = Duration::from_secs(3);
const USES_KEY: &str = "cameras";

pub(super) struct Looked {
    pub root: PathBuf,
    pub snapshot: Snapshot,
    pub own_captures: Vec<u32>,
    pub settings_pid: Option<u32>,
}

#[derive(Default)]
pub(super) struct UseWatch {
    in_use: InUse,
    board: UseBoard,
    looking: JoinSet<InUse>,
    look_again: bool,
    next_look_at: Option<Instant>,
    streaming_since: Option<Instant>,
}

impl UseWatch {
    pub(super) fn look(&mut self, at: Looked) {
        let now = Instant::now();
        if at.snapshot.read_cameras().next().is_none() {
            self.nothing_read();
            return;
        }
        let streaming = at
            .snapshot
            .read_cameras()
            .any(|camera| camera.streams() > 0);
        if streaming {
            self.streaming_since.get_or_insert(now);
        } else {
            self.streaming_since = None;
        }
        self.look_again = !self.looking.is_empty();
        if self.look_again {
            return;
        }
        let settles_at = self.streaming_since.map(|since| since + SETTLES_AFTER);
        let certainty = match settles_at {
            Some(settles_at) if now < settles_at => Certainty::Early,
            _ => Certainty::Settled,
        };
        self.next_look_at = match certainty {
            Certainty::Early => settles_at,
            Certainty::Settled => streaming.then(|| now + LOOK_EVERY),
        };
        self.looking.spawn(found(at, certainty));
    }

    fn nothing_read(&mut self) {
        self.looking = JoinSet::new();
        self.look_again = false;
        self.next_look_at = None;
        self.streaming_since = None;
        self.take(InUse::default());
    }

    fn take(&mut self, in_use: InUse) {
        self.board.update(in_use.uses(), Moment::now());
        self.in_use = in_use;
    }

    pub(super) async fn found(&mut self) {
        match self.looking.join_next().await {
            Some(looked) => self.take(looked.expect("a look never panics")),
            None => future::pending().await,
        }
    }

    pub(super) fn wants_another_look(&self) -> bool {
        self.look_again
    }

    #[must_use]
    pub(super) fn next_look_at(&self) -> Option<Instant> {
        self.next_look_at.filter(|_| self.looking.is_empty())
    }

    #[must_use]
    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.board.next_deadline()
    }

    pub(super) fn expire(&mut self) {
        self.board.expire(Instant::now());
    }

    #[must_use]
    pub(super) fn names_on(&self, camera: &str) -> Vec<String> {
        self.in_use.names_on(camera)
    }

    #[must_use]
    pub(super) fn view(&self, off: bool) -> Value {
        json!({
            "apps": self.board.apps_with_uses(USES_KEY),
            "recent": self.board.recent(),
            "off": off,
        })
    }
}

async fn found(at: Looked, certainty: Certainty) -> InUse {
    let Looked {
        root,
        snapshot,
        own_captures,
        settings_pid,
    } = at;
    let devices: Vec<PathBuf> = snapshot
        .read_cameras()
        .filter(|camera| camera.streams() > 0)
        .map(|camera| camera.device.clone())
        .collect();
    let holders =
        task::spawn_blocking(move || loopback_users::holders(&root, &devices, &own_captures))
            .await
            .expect("reading /proc never panics");
    let mars_own: Vec<u32> = viewers::shell_pid()
        .await
        .into_iter()
        .chain(settings_pid)
        .collect();
    InUse::found(&snapshot, &holders, &mars_own, certainty).await
}
