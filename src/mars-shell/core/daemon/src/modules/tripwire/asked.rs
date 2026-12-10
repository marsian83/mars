use serde_json::{Value, json};

use super::change::{Change, Phase};
use super::meaning;

const CONFIRMED: &str = "Confirmed. Your account keeps this access.";
const REMOVED: &str = "Removed. Anything already started with it keeps it until you log out.";

#[derive(Debug)]
pub(super) struct Row {
    pub(super) prompt: String,
    pub(super) change: Change,
    pub(super) phase: Phase,
}

#[derive(Debug, Default)]
pub(super) struct Asked {
    rows: Vec<Row>,
    set_aside: Vec<Change>,
    seen: Vec<Change>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Reconciled {
    pub(super) gone: Vec<String>,
    pub(super) new: Vec<Change>,
}

impl Asked {
    #[must_use]
    pub(super) fn reconciled(&mut self, waiting: &[Change]) -> Reconciled {
        if waiting.iter().any(|change| !self.seen.contains(change)) {
            self.set_aside.clear();
        }
        self.set_aside.retain(|change| waiting.contains(change));
        self.seen = waiting.to_vec();
        let gone = self
            .rows
            .iter()
            .filter(|row| row.phase.is_waiting() && !waiting.contains(&row.change))
            .map(|row| row.prompt.clone())
            .collect();
        let new = waiting
            .iter()
            .filter(|change| !self.rows.iter().any(|row| row.change == **change))
            .filter(|change| !self.set_aside.contains(change))
            .cloned()
            .collect();
        Reconciled { gone, new }
    }

    pub(super) fn add(&mut self, row: Row) {
        self.rows.push(row);
    }

    pub(super) fn forget(&mut self, prompt: &str) {
        self.rows.retain(|row| row.prompt != prompt);
    }

    pub(super) fn set_aside(&mut self, prompt: &str) {
        let Some(at) = self.rows.iter().position(|row| row.prompt == prompt) else {
            return;
        };
        self.set_aside.push(self.rows.remove(at).change);
    }

    #[must_use]
    pub(super) fn row(&self, prompt: &str) -> Option<&Row> {
        self.rows.iter().find(|row| row.prompt == prompt)
    }

    pub(super) fn set_phase(&mut self, prompt: &str, phase: Phase) {
        if let Some(row) = self.rows.iter_mut().find(|row| row.prompt == prompt) {
            row.phase = phase;
        }
    }
}

#[must_use]
pub(super) fn note(phase: Phase) -> Option<&'static str> {
    match phase {
        Phase::Confirmed => Some(CONFIRMED),
        Phase::Removed => Some(REMOVED),
        Phase::Asking | Phase::Confirming | Phase::Undoing | Phase::Failed => None,
    }
}

#[must_use]
pub(super) fn fields(change: &Change) -> Value {
    let meaning = meaning::of(&change.group);
    json!({
        "group": change.group,
        "title": format!("Your account was added to “{}”", change.group),
        "meaning": meaning.words,
        "grave": meaning.reach.is_grave(),
        "at": change.at_ms(),
        "phase": Phase::Asking.wire(),
        "note": null,
        "error": null,
    })
}

#[must_use]
pub(super) fn answered_fields(phase: Phase) -> Value {
    json!({"phase": phase.wire(), "note": note(phase), "error": null})
}
