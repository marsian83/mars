use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use super::super::files::trash::Trashed;
use super::super::props::permissions::Before;
use super::job::{JobId, JobKind};
use super::manifest::{Contents, Manifest};
use crate::util::fingerprint::{Fingerprint, ItemId};
use crate::util::{random_hex, wire_path};

pub(super) const UNDO_LASTS: Duration = Duration::from_mins(10);
const MOST_TOKENS: usize = 20;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) enum Undoable {
    Placed {
        #[serde(with = "wire_path::one")]
        now_at: PathBuf,
        #[serde(with = "wire_path::one")]
        came_from: PathBuf,
        print: Fingerprint,
        contents: Contents,
        copied_from: Option<ItemId>,
    },
    Trashed(Trashed),
    Mode {
        #[serde(with = "wire_path::one")]
        path: PathBuf,
        print: Fingerprint,
        before: Before,
    },
    Made {
        #[serde(with = "wire_path::one")]
        path: PathBuf,
        print: Fingerprint,
        folder: bool,
    },
    Emptied(MergedFolder),
    Forever {
        #[serde(with = "wire_path::one")]
        path: PathBuf,
        removal: Removal,
    },
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct MergedFolder {
    #[serde(with = "wire_path::one")]
    pub path: PathBuf,
    pub before: Before,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) enum Removal {
    Whole(Fingerprint),
    AsMade(Manifest),
}

impl Undoable {
    #[must_use]
    pub(super) fn deletes_for_good(&self) -> bool {
        matches!(self, Undoable::Forever { .. })
    }

    #[must_use]
    pub(super) fn shown_path(&self) -> &Path {
        match self {
            Undoable::Placed { now_at, .. } => now_at,
            Undoable::Trashed(trashed) => &trashed.original,
            Undoable::Emptied(folder) => &folder.path,
            Undoable::Mode { path, .. }
            | Undoable::Made { path, .. }
            | Undoable::Forever { path, .. } => path,
        }
    }

    #[must_use]
    pub(super) fn returns_to(&self) -> &Path {
        match self {
            Undoable::Placed { came_from, .. } => came_from,
            Undoable::Trashed(trashed) => &trashed.original,
            Undoable::Emptied(folder) => &folder.path,
            Undoable::Mode { path, .. }
            | Undoable::Made { path, .. }
            | Undoable::Forever { path, .. } => path,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct UndoPlan {
    pub undoes: Option<JobKind>,
    pub items: Vec<Undoable>,
}

impl UndoPlan {
    #[must_use]
    pub(super) fn deletes_for_good(&self) -> bool {
        self.items.iter().any(Undoable::deletes_for_good)
    }
}

struct Token {
    text: String,
    job: Option<JobId>,
    window: Option<String>,
    until: Instant,
    plan: Arc<UndoPlan>,
}

impl Token {
    fn usable_by(&self, window: Option<&str>) -> bool {
        !self.plan.deletes_for_good() || (self.window.is_some() && self.window.as_deref() == window)
    }
}

#[derive(Default)]
pub(super) struct UndoBook {
    tokens: Vec<Token>,
}

impl UndoBook {
    pub(super) fn keep(
        &mut self,
        job: JobId,
        window: Option<String>,
        plan: UndoPlan,
        now: Instant,
    ) {
        let ownerless = plan.deletes_for_good() && window.is_none();
        if plan.undoes == Some(JobKind::Delete) || ownerless {
            return;
        }
        self.keep_for(Some(job), window, plan, now);
    }

    pub(super) fn keep_standalone(
        &mut self,
        window: Option<String>,
        plan: UndoPlan,
        now: Instant,
    ) -> Option<String> {
        self.keep_for(None, window, plan, now)
    }

    fn keep_for(
        &mut self,
        job: Option<JobId>,
        window: Option<String>,
        plan: UndoPlan,
        now: Instant,
    ) -> Option<String> {
        if plan.items.is_empty() {
            return None;
        }
        let text = random_hex();
        self.tokens.push(Token {
            text: text.clone(),
            job,
            window,
            until: now + UNDO_LASTS,
            plan: Arc::new(plan),
        });
        if self.tokens.len() > MOST_TOKENS {
            self.tokens.remove(0);
        }
        Some(text)
    }

    #[must_use]
    pub(super) fn token_of(&self, job: JobId, now: Instant) -> Option<&str> {
        self.live_of(job, now, false)
            .map(|token| token.text.as_str())
    }

    #[must_use]
    pub(super) fn forever_of(&self, job: JobId, now: Instant) -> Option<(&str, usize)> {
        self.live_of(job, now, true)
            .map(|token| (token.text.as_str(), token.plan.items.len()))
    }

    fn live_of(&self, job: JobId, now: Instant, deleting: bool) -> Option<&Token> {
        self.tokens.iter().find(|token| {
            token.job == Some(job) && token.until > now && token.plan.deletes_for_good() == deleting
        })
    }

    pub(super) fn take(
        &mut self,
        text: &str,
        window: Option<&str>,
        now: Instant,
    ) -> Option<Arc<UndoPlan>> {
        self.forget_expired(now);
        let at = self
            .tokens
            .iter()
            .position(|token| token.text == text && token.usable_by(window))?;
        Some(self.tokens.remove(at).plan)
    }

    pub(super) fn latest_of(&self, window: &str, now: Instant) -> Option<&str> {
        self.tokens
            .iter()
            .rev()
            .find(|token| {
                token.until > now
                    && token.window.as_deref() == Some(window)
                    && !token.plan.deletes_for_good()
            })
            .map(|token| token.text.as_str())
    }

    pub(super) fn forget_expired(&mut self, now: Instant) {
        self.tokens.retain(|token| token.until > now);
    }

    #[must_use]
    pub(super) fn next_expiry(&self) -> Option<Instant> {
        self.tokens.iter().map(|token| token.until).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(items: usize) -> UndoPlan {
        let item = Undoable::Placed {
            now_at: PathBuf::from("/b/a"),
            came_from: PathBuf::from("/a/a"),
            print: Fingerprint::read(Path::new("/")).unwrap(),
            contents: Contents::Unlisted,
            copied_from: None,
        };
        UndoPlan {
            undoes: Some(JobKind::Move),
            items: vec![item; items],
        }
    }

    #[test]
    fn tokens_last_ten_minutes_are_used_once_and_keep_the_newest_twenty() {
        let now = Instant::now();
        let mut book = UndoBook::default();
        book.keep(JobId(1), None, plan(0), now);
        assert_eq!(book.token_of(JobId(1), now), None);
        for id in 1..=21 {
            book.keep(JobId(id), None, plan(1), now);
        }
        assert_eq!(book.token_of(JobId(1), now), None);
        let token = book.token_of(JobId(2), now).unwrap().to_string();
        assert!(book.token_of(JobId(2), now + UNDO_LASTS).is_none());
        assert!(book.take(&token, None, now).is_some());
        assert!(book.take(&token, None, now).is_none());
        let late = book.token_of(JobId(3), now).unwrap().to_string();
        assert!(book.take(&late, None, now + UNDO_LASTS).is_none());
    }

    #[test]
    fn the_latest_token_of_a_window_is_found_and_standalone_ones_count() {
        let now = Instant::now();
        let mut book = UndoBook::default();
        book.keep(JobId(1), Some("w1".into()), plan(1), now);
        let made = book
            .keep_standalone(Some("w1".into()), plan(1), now)
            .unwrap();
        book.keep(JobId(2), Some("w2".into()), plan(1), now);
        assert_eq!(book.latest_of("w1", now), Some(made.as_str()));
        assert_eq!(book.latest_of("w3", now), None);
        assert_eq!(book.latest_of("w1", now + UNDO_LASTS), None);
        assert!(book.keep_standalone(None, plan(0), now).is_none());
    }
}
