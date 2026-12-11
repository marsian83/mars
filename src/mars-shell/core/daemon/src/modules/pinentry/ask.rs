use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::text;
use crate::util::requester::Requester;

const LONGEST_MESSAGE: usize = 1000;
const LONGEST_ERROR: usize = 200;
const LONGEST_LABEL: usize = 40;
const LONGEST_REQUESTER_FIELD: usize = 400;
const PIN_WORDS: [&str; 2] = ["PIN", "PUK"];

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Passphrase,
    Confirm,
    Message,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Purpose {
    Passphrase,
    Pin,
    New,
    Confirm,
    Message,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Expects {
    Passphrase,
    NewPassphrase,
    GoAhead,
}

#[derive(Deserialize)]
pub(super) struct Ask {
    kind: Kind,
    description: Option<String>,
    prompt: Option<String>,
    error: Option<String>,
    ok: Option<String>,
    cancel: Option<String>,
    #[serde(default)]
    new: bool,
    #[serde(default)]
    refusable: bool,
    pub(super) pid: Option<u32>,
}

impl Ask {
    #[must_use]
    pub(super) fn expects(&self) -> Expects {
        match self.kind {
            Kind::Passphrase if self.new => Expects::NewPassphrase,
            Kind::Passphrase => Expects::Passphrase,
            Kind::Confirm | Kind::Message => Expects::GoAhead,
        }
    }

    #[must_use]
    pub(super) fn error(&self) -> Option<String> {
        self.error
            .as_deref()
            .and_then(|error| text::one_line(error, LONGEST_ERROR))
    }

    #[must_use]
    pub(super) fn row(&self, requester: Option<&Requester>, failed: u32) -> Value {
        let message = self.description.as_deref();
        let asks_passphrase = self.kind == Kind::Passphrase;
        json!({
            "source": "gnupg",
            "purpose": self.purpose(),
            "message": message.and_then(|message| text::paragraphs(message, LONGEST_MESSAGE)),
            "requester": requester.map(shown_requester),
            "continue": if asks_passphrase { None } else { self.ok.as_deref().and_then(shown_label) },
            "cancel": self.cancel.as_deref().and_then(shown_label),
            "phase": "asking",
            "ask": asks_passphrase.then(|| json!({"echo": false, "new": self.new})),
            "confirm": !asks_passphrase,
            "refusable": self.refusable,
            "error": self.error(),
            "info": null,
            "failed": failed,
        })
    }

    fn purpose(&self) -> Purpose {
        match self.kind {
            Kind::Passphrase if self.asks_pin() => Purpose::Pin,
            Kind::Passphrase if self.new => Purpose::New,
            Kind::Passphrase => Purpose::Passphrase,
            Kind::Confirm => Purpose::Confirm,
            Kind::Message => Purpose::Message,
        }
    }

    fn asks_pin(&self) -> bool {
        self.prompt.as_deref().is_some_and(|prompt| {
            prompt
                .split(|letter: char| !letter.is_alphanumeric())
                .any(|word| PIN_WORDS.contains(&word))
        })
    }
}

fn shown_label(label: &str) -> Option<String> {
    text::label(label, LONGEST_LABEL)
}

fn shown_requester(requester: &Requester) -> Value {
    let mut shown = requester.to_json();
    if let Some(fields) = shown.as_object_mut() {
        for field in fields.values_mut() {
            if let Value::String(text) = field {
                *field = json!(text::one_line(text, LONGEST_REQUESTER_FIELD));
            }
        }
    }
    shown
}
