use std::time::{Duration, Instant};

use super::note::Note;

const SHORTEST_STAY_AFTER_HOVER: Duration = Duration::from_millis(1500);

pub(super) struct Toast {
    pub(super) note: Note,
    pub(super) shows_words: bool,
    deadline: Option<Instant>,
}

#[derive(Default)]
pub(super) struct Toasts {
    oldest_first: Vec<Toast>,
    hovered: bool,
}

impl Toasts {
    pub(super) fn show(&mut self, note: Note, now: Instant) {
        let deadline = deadline(&note, self.hovered, now);
        if let Some(toast) = self
            .oldest_first
            .iter_mut()
            .find(|toast| toast.note.id == note.id)
        {
            toast.note = note;
            toast.deadline = deadline;
            return;
        }
        self.oldest_first.push(Toast {
            note,
            shows_words: true,
            deadline,
        });
    }

    pub(super) fn show_words(&mut self, id: u32, shows_words: bool) {
        for toast in &mut self.oldest_first {
            if toast.note.id == id {
                toast.shows_words = shows_words;
            }
        }
    }

    pub(super) fn update(&mut self, note: &Note) -> bool {
        let Some(shown) = self.note_mut(note.id) else {
            return false;
        };
        *shown = note.clone();
        true
    }

    #[must_use]
    pub(super) fn len(&self) -> usize {
        self.oldest_first.len()
    }

    #[must_use]
    pub(super) fn oldest(&self) -> Option<u32> {
        self.oldest_first.first().map(|toast| toast.note.id)
    }

    #[must_use]
    pub(super) fn newest(&self) -> Option<u32> {
        self.oldest_first.last().map(|toast| toast.note.id)
    }

    pub(super) fn remove(&mut self, id: u32) -> Option<Note> {
        let at = self
            .oldest_first
            .iter()
            .position(|toast| toast.note.id == id)?;
        let toast = self.oldest_first.remove(at);
        if self.oldest_first.is_empty() {
            self.hovered = false;
        }
        Some(toast.note)
    }

    pub(super) fn note_mut(&mut self, id: u32) -> Option<&mut Note> {
        self.oldest_first
            .iter_mut()
            .find(|toast| toast.note.id == id)
            .map(|toast| &mut toast.note)
    }

    pub(super) fn clear(&mut self) {
        if !self.oldest_first.is_empty() {
            self.oldest_first.clear();
            self.hovered = false;
        }
    }

    #[must_use]
    pub(super) fn due(&self, now: Instant) -> Vec<u32> {
        self.oldest_first
            .iter()
            .filter(|toast| toast.deadline.is_some_and(|deadline| deadline <= now))
            .map(|toast| toast.note.id)
            .collect()
    }

    pub(super) fn next_deadline(&self) -> Option<Instant> {
        self.oldest_first
            .iter()
            .filter_map(|toast| toast.deadline)
            .min()
    }

    pub(super) fn set_hovered(&mut self, hovered: bool, now: Instant) {
        self.hovered = hovered;
        for toast in &mut self.oldest_first {
            let Some(timeout) = toast.note.timeout else {
                continue;
            };
            toast.deadline = (!hovered).then(|| now + SHORTEST_STAY_AFTER_HOVER.max(timeout / 2));
        }
    }

    pub(super) fn shown_newest_first(&self) -> impl Iterator<Item = &Toast> {
        self.oldest_first.iter().rev()
    }

    pub(super) fn newest_first(&self) -> impl Iterator<Item = &Note> {
        self.oldest_first.iter().rev().map(|toast| &toast.note)
    }

    pub(super) fn oldest_first(&self) -> impl Iterator<Item = &Note> {
        self.oldest_first.iter().map(|toast| &toast.note)
    }
}

fn deadline(note: &Note, hovered: bool, now: Instant) -> Option<Instant> {
    note.timeout
        .filter(|_| !hovered)
        .map(|timeout| now + timeout)
}
