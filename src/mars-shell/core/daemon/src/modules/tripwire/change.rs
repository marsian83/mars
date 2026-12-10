use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(super) struct Change {
    pub(super) group: String,
    pub(super) at: i64,
}

impl Change {
    #[must_use]
    pub(super) fn at_ms(&self) -> i64 {
        self.at.saturating_mul(1000)
    }
}

pub(super) fn waiting(text: &str) -> serde_json::Result<Vec<Change>> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(text)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Confirm,
    Undo,
}

impl Choice {
    #[must_use]
    pub(super) fn named(word: &str) -> Option<Choice> {
        match word {
            "confirm" => Some(Choice::Confirm),
            "undo" => Some(Choice::Undo),
            _ => None,
        }
    }

    #[must_use]
    pub(super) fn word(self) -> &'static str {
        match self {
            Choice::Confirm => "confirm",
            Choice::Undo => "undo",
        }
    }

    #[must_use]
    pub(super) fn while_asking_root(self) -> Phase {
        match self {
            Choice::Confirm => Phase::Confirming,
            Choice::Undo => Phase::Undoing,
        }
    }

    #[must_use]
    pub(super) fn answered(self) -> Phase {
        match self {
            Choice::Confirm => Phase::Confirmed,
            Choice::Undo => Phase::Removed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Asking,
    Confirming,
    Undoing,
    Confirmed,
    Removed,
    Failed,
}

impl Phase {
    #[must_use]
    pub(super) fn wire(self) -> &'static str {
        match self {
            Phase::Asking => "asking",
            Phase::Confirming => "confirming",
            Phase::Undoing => "undoing",
            Phase::Confirmed => "confirmed",
            Phase::Removed => "removed",
            Phase::Failed => "failed",
        }
    }

    #[must_use]
    pub(super) fn is_answered(self) -> bool {
        matches!(self, Phase::Confirmed | Phase::Removed)
    }

    #[must_use]
    pub(super) fn is_waiting(self) -> bool {
        matches!(self, Phase::Asking | Phase::Failed)
    }
}
