use std::time::Duration;

use crate::asking::{Kind, Question};
use crate::wire;

#[derive(Default)]
pub(crate) struct Settings {
    description: Option<String>,
    prompt: Option<String>,
    error: Option<String>,
    ok: Option<String>,
    cancel: Option<String>,
    not_ok: Option<String>,
    repeat: bool,
    owner: Option<u32>,
    timeout: Option<Duration>,
}

impl Settings {
    pub(crate) fn apply(&mut self, command: &str, argument: &[u8]) -> bool {
        let text = || Some(wire::decoded(argument)).filter(|text| !text.is_empty());
        match command {
            "SETDESC" => self.description = text(),
            "SETPROMPT" => self.prompt = text(),
            "SETERROR" => self.error = text(),
            "SETOK" => self.ok = text(),
            "SETCANCEL" => self.cancel = text(),
            "SETNOTOK" => self.not_ok = text(),
            "SETREPEAT" => self.repeat = true,
            "SETTIMEOUT" => self.timeout = seconds(argument),
            _ => return false,
        }
        true
    }

    pub(crate) fn set_owner(&mut self, pid: Option<u32>) {
        self.owner = pid;
    }

    pub(crate) fn reset(&mut self) {
        *self = Settings {
            owner: self.owner,
            timeout: self.timeout,
            ..Settings::default()
        };
    }

    pub(crate) fn asked(&mut self, kind: Kind) {
        self.error = None;
        if kind == Kind::Passphrase {
            self.repeat = false;
        }
    }

    pub(crate) fn repeats(&self) -> bool {
        self.repeat
    }

    pub(crate) fn question(&self, kind: Kind) -> Question<'_> {
        let cancel = match kind {
            Kind::Passphrase => self.cancel.as_deref(),
            Kind::Confirm => self.not_ok.as_deref().or(self.cancel.as_deref()),
            Kind::Message => None,
        };
        Question {
            kind,
            description: self.description.as_deref(),
            prompt: self.prompt.as_deref(),
            error: self.error.as_deref(),
            ok: self.ok.as_deref(),
            cancel,
            new: kind == Kind::Passphrase && self.repeat,
            refusable: kind == Kind::Confirm && self.not_ok.is_some(),
            pid: self.owner,
            timeout: self.timeout,
        }
    }
}

fn seconds(argument: &[u8]) -> Option<Duration> {
    let count: u32 = str::from_utf8(argument).ok()?.trim().parse().ok()?;
    (count > 0).then(|| Duration::from_secs(u64::from(count)))
}
