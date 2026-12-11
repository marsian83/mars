use std::time::Duration;

use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Passphrase,
    Confirm,
    Message,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Passphrase => "passphrase",
            Kind::Confirm => "confirm",
            Kind::Message => "message",
        }
    }
}

pub(crate) struct Question<'a> {
    pub(crate) kind: Kind,
    pub(crate) description: Option<&'a str>,
    pub(crate) prompt: Option<&'a str>,
    pub(crate) error: Option<&'a str>,
    pub(crate) ok: Option<&'a str>,
    pub(crate) cancel: Option<&'a str>,
    pub(crate) new: bool,
    pub(crate) refusable: bool,
    pub(crate) pid: Option<u32>,
    pub(crate) timeout: Option<Duration>,
}

impl Question<'_> {
    pub(crate) fn to_args(&self) -> Value {
        json!({
            "kind": self.kind.as_str(),
            "description": self.description,
            "prompt": self.prompt,
            "error": self.error,
            "ok": self.ok,
            "cancel": self.cancel,
            "new": self.new,
            "refusable": self.refusable,
            "pid": self.pid,
        })
    }
}

pub(crate) struct Answer(pub(crate) String);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unanswered {
    Dismissed,
    Refused,
    TimedOut,
    Unavailable,
    CallerGone,
}

pub(crate) trait Asker {
    fn ask(&mut self, question: &Question<'_>) -> Result<Answer, Unanswered>;
}
