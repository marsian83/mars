use std::collections::BTreeSet;
use std::io;
use std::io::ErrorKind;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tokio::fs;
use tokio::task;

use super::rows::RowId;
use super::trying::TryKey;
use crate::util::atomic_file::{Link, write_atomically};

pub(super) const NOTES_MOST: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Stage {
    First,
    After,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Greeting {
    OpenWelcome,
    Note { left: usize },
    Quiet,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Progress {
    pub(super) stage: Stage,
    #[serde(default)]
    pub(super) hidden: BTreeSet<RowId>,
    #[serde(default)]
    pub(super) tried: BTreeSet<TryKey>,
    #[serde(default)]
    pub(super) notes: u32,
    #[serde(default)]
    pub(super) done: BTreeSet<RowId>,
}

impl Progress {
    #[must_use]
    pub(super) const fn finished() -> Progress {
        Progress {
            stage: Stage::Finished,
            hidden: BTreeSet::new(),
            tried: BTreeSet::new(),
            notes: 0,
            done: BTreeSet::new(),
        }
    }

    pub(super) async fn load(file: &Path) -> Progress {
        let bytes = match fs::read(file).await {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Progress::finished(),
            Err(error) => {
                log::warn!("welcome: reading {}: {error}", file.display());
                return Progress::finished();
            }
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            log::warn!("welcome: {} doesn't parse: {error}", file.display());
            Progress::finished()
        })
    }

    pub(super) async fn save(&self, file: &Path) -> io::Result<()> {
        let text = serde_json::to_vec(self)?;
        let file = file.to_path_buf();
        task::spawn_blocking(move || write_atomically(&file, &text, Link::Replace))
            .await
            .map_err(io::Error::other)?
    }

    pub(super) fn closed(&mut self, left: usize) {
        self.stage = match self.stage {
            Stage::First | Stage::After if left == 0 => Stage::Finished,
            Stage::First | Stage::After => Stage::After,
            Stage::Finished => Stage::Finished,
        };
    }

    #[must_use]
    pub(super) fn greeting(&self, left: usize) -> Greeting {
        match self.stage {
            Stage::First => Greeting::OpenWelcome,
            Stage::After if left > 0 && self.notes < NOTES_MOST => Greeting::Note { left },
            Stage::After | Stage::Finished => Greeting::Quiet,
        }
    }

    pub(super) fn remember_done(&mut self, row: RowId) {
        if self.stage != Stage::Finished {
            self.done.insert(row);
        }
    }
}
