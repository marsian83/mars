use serde_json::{Value, json};

const MORNING: &str = "morning";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Length {
    Morning,
    Seconds(u64),
}

impl Length {
    #[must_use]
    pub(super) fn saved(value: &Value) -> Option<Length> {
        match value {
            Value::String(word) if word == MORNING => Some(Length::Morning),
            other => other.as_u64().map(Length::Seconds),
        }
    }

    #[must_use]
    pub(super) fn json(self) -> Value {
        match self {
            Length::Morning => json!(MORNING),
            Length::Seconds(seconds) => json!(seconds),
        }
    }
}
