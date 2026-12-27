use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::process::Command;
use tokio::sync::watch;
use tokio::task::{self, JoinError};

use crate::modules::theme::settings_file::AccessibilitySetting;
use crate::util::atomic_file::{Link, write_atomically};
use crate::util::xdg;

const DCONF: &str = "dconf";
const NOTE: &str = "mars/apps-before-reduce-motion.json";
const KEYS: [Key; 2] = [
    Key {
        path: "/org/gnome/desktop/interface/enable-animations",
        reduced: "false",
    },
    Key {
        path: "/org/gnome/desktop/a11y/interface/reduced-motion",
        reduced: "'reduce'",
    },
];

struct Key {
    path: &'static str,
    reduced: &'static str,
}

impl Key {
    fn is_reduced(&self, value: &Value) -> bool {
        value.as_deref() == Some(self.reduced)
    }
}

type Value = Option<String>;
type Values = BTreeMap<String, Value>;

#[derive(Debug, Error)]
enum AppsError {
    #[error("{DCONF} {asked}: {said}")]
    Refused { asked: String, said: String },
    #[error("{DCONF}: {0}")]
    NotRun(io::Error),
    #[error("{}: {source}", path.display())]
    Note { path: PathBuf, source: io::Error },
    #[error("{}: {source}", path.display())]
    NoteUnreadable {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error(transparent)]
    Join(#[from] JoinError),
}

#[derive(Debug, Deserialize, Serialize)]
struct Before {
    theirs: Values,
    told: bool,
}

pub(super) struct Apps {
    note: PathBuf,
    chosen: watch::Sender<Option<AccessibilitySetting>>,
}

impl Apps {
    pub(super) fn of_this_person() -> Apps {
        Apps {
            note: xdg::user_state().join(NOTE),
            chosen: watch::Sender::new(None),
        }
    }

    pub(super) async fn are_told(&self) -> bool {
        matches!(tokio::fs::try_exists(&self.note).await, Ok(true))
    }

    pub(super) fn follow(&self, chosen: AccessibilitySetting) {
        self.chosen.send_replace(Some(chosen));
    }

    pub(super) async fn kept_in_step(&self) {
        let mut choices = self.chosen.subscribe();
        loop {
            let latest = *choices.borrow_and_update();
            if let Some(chosen) = latest
                && let Err(error) = self.in_step_with(chosen).await
            {
                log::warn!("accessibility: telling the apps: {error}");
            }
            if choices.changed().await.is_err() {
                return;
            }
        }
    }

    async fn in_step_with(&self, chosen: AccessibilitySetting) -> Result<(), AppsError> {
        match (self.before().await?, chosen.reduce_motion) {
            (None, false) => Ok(()),
            (Some(before), true) if before.told => Ok(()),
            (before, true) => self.told_to_reduce(before).await,
            (Some(before), false) => self.put_back(before).await,
        }
    }

    async fn told_to_reduce(&self, before: Option<Before>) -> Result<(), AppsError> {
        let unfinished = before.is_some();
        let now = values_now().await?;
        let mut theirs = before.map(|before| before.theirs).unwrap_or_default();
        for key in &KEYS {
            if !key.is_reduced(&now[key.path]) || !theirs.contains_key(key.path) {
                theirs.insert(key.path.to_string(), now[key.path].clone());
            }
        }
        let mut before = Before {
            theirs,
            told: false,
        };
        self.noted(&before).await?;
        for key in &KEYS {
            if unfinished || !key.is_reduced(&now[key.path]) {
                dconf(&["write", key.path, key.reduced]).await?;
            }
        }
        before.told = true;
        self.noted(&before).await
    }

    async fn put_back(&self, mut before: Before) -> Result<(), AppsError> {
        let unfinished = !before.told;
        before.told = false;
        self.noted(&before).await?;
        let now = values_now().await?;
        for key in &KEYS {
            let now = &now[key.path];
            let theirs = match before.theirs.get(key.path) {
                Some(theirs) if key.is_reduced(now) => theirs,
                _ => now,
            };
            if theirs == now && !unfinished {
                continue;
            }
            match theirs {
                Some(theirs) => dconf(&["write", key.path, theirs]).await?,
                None => dconf(&["reset", key.path]).await?,
            };
        }
        tokio::fs::remove_file(&self.note)
            .await
            .map_err(|source| self.note_failed(source))
    }

    async fn before(&self) -> Result<Option<Before>, AppsError> {
        let text = match tokio::fs::read(&self.note).await {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(self.note_failed(source)),
        };
        serde_json::from_slice(&text)
            .map(Some)
            .map_err(|source| AppsError::NoteUnreadable {
                path: self.note.clone(),
                source,
            })
    }

    async fn noted(&self, before: &Before) -> Result<(), AppsError> {
        let text = serde_json::to_vec(before).expect("a map of texts serialises");
        let note = self.note.clone();
        task::spawn_blocking(move || write_atomically(&note, &text, Link::Replace))
            .await?
            .map_err(|source| self.note_failed(source))
    }

    fn note_failed(&self, source: io::Error) -> AppsError {
        AppsError::Note {
            path: self.note.clone(),
            source,
        }
    }
}

async fn values_now() -> Result<Values, AppsError> {
    let mut values = Values::new();
    for key in &KEYS {
        values.insert(key.path.to_string(), value(key.path).await?);
    }
    Ok(values)
}

async fn value(path: &str) -> Result<Value, AppsError> {
    let said = dconf(&["read", path]).await?;
    let said = said.trim();
    Ok((!said.is_empty()).then(|| said.to_string()))
}

async fn dconf(asked: &[&str]) -> Result<String, AppsError> {
    let output = Command::new(DCONF)
        .args(asked)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(AppsError::NotRun)?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(AppsError::Refused {
        asked: asked.join(" "),
        said: String::from_utf8_lossy(&output.stderr).trim().to_string(),
    })
}
