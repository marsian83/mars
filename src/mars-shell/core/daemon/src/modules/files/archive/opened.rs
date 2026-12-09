use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::index::Index;
use super::password::Lock;
use super::reading::Reading;
use super::unlocked::Unlocked;
use crate::util::fingerprint::Fingerprint;
use crate::util::helper::Failure;

pub(super) enum State {
    Loading { fraction: f64, index: Index },
    Ready(Index),
    Failed(Failure),
}

impl State {
    pub(super) fn loading() -> State {
        State::Loading {
            fraction: 0.0,
            index: Index::new(""),
        }
    }
}

pub(super) struct Opened {
    pub(super) state: State,
    pub(super) generation: u64,
    pub(super) reading: Option<Reading>,
    pub(super) folders: HashMap<PathBuf, (String, u64)>,
    pub(super) lock: Lock,
    pub(super) identity: Option<Fingerprint>,
}

impl Opened {
    pub(super) fn remember_password(&self, unlocked: &Unlocked) {
        if let (Some(identity), Some(password)) = (self.identity, &self.lock.password) {
            unlocked.keep(identity, password);
        }
    }

    pub(super) fn forget_password(&mut self, unlocked: &Unlocked) {
        if let Some(identity) = self.identity.take() {
            unlocked.forget(identity);
        }
    }
}

pub(super) fn place_of(archive: &Path, state: &State) -> Value {
    let (loading, fraction, format, encrypted, skipped, error) = match state {
        State::Loading { fraction, .. } => (true, Some(*fraction), None, false, 0, None),
        State::Ready(index) => (
            false,
            None,
            Some(index.format.clone()),
            index.encrypted,
            index.skipped,
            None,
        ),
        State::Failed(failure) => (false, None, None, false, 0, Some(failure.code.clone())),
    };
    let writable = matches!(state, State::Ready(index) if index.tool.is_some());
    json!({
        "path": archive.to_string_lossy(),
        "format": format,
        "writable": writable,
        "loading": loading,
        "fraction": fraction,
        "encrypted": encrypted,
        "skipped": skipped,
        "error": error,
    })
}
