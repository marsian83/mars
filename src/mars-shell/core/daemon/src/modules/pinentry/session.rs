use std::mem;

use serde_json::{Value, json};

use super::ask::{Ask, Expects};
use crate::hub::Hub;
use crate::mailbox::{CmdError, Reply};
use crate::module::Ctx;
use crate::util::requester::Requester;

const PROMPT_KIND: &str = "auth";
const REFUSED_IN_A_PASSPHRASE: [char; 3] = ['\n', '\r', '\0'];

struct Asking {
    expects: Expects,
    reply: Reply,
}

pub(super) struct Session {
    pub(super) pid: Option<u32>,
    row: Option<String>,
    asking: Option<Asking>,
    passphrase_answered: bool,
    failed: u32,
}

impl Session {
    #[must_use]
    pub(super) fn new(pid: Option<u32>) -> Session {
        Session {
            pid,
            row: None,
            asking: None,
            passphrase_answered: false,
            failed: 0,
        }
    }

    #[must_use]
    pub(super) fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    #[must_use]
    pub(super) fn has_a_row(&self) -> bool {
        self.row.is_some()
    }

    #[must_use]
    pub(super) fn owns(&self, row: &str) -> bool {
        self.row.as_deref() == Some(row)
    }

    pub(super) fn ask(
        &mut self,
        ctx: &Ctx,
        ask: &Ask,
        requester: Option<&Requester>,
        reply: Reply,
    ) {
        let after_a_passphrase = mem::take(&mut self.passphrase_answered);
        if ask.error().is_none() {
            self.failed = 0;
        } else if after_a_passphrase {
            self.failed += 1;
        }
        let fields = ask.row(requester, self.failed);
        match &self.row {
            Some(row) => ctx.hub.prompt_update(row, &fields),
            None => self.row = Some(ctx.hub.prompt_add(ctx.id, PROMPT_KIND, &fields)),
        }
        self.asking = Some(Asking {
            expects: ask.expects(),
            reply,
        });
    }

    pub(super) fn answer(&mut self, hub: &Hub, text: Option<&str>) -> Result<(), CmdError> {
        let Some(asking) = &self.asking else {
            return Err(CmdError::not_found("nothing is being asked".into()));
        };
        let answer = answer_to(asking.expects, text)?;
        if asking.expects == Expects::GoAhead {
            self.remove_row(hub);
        } else {
            self.passphrase_answered = true;
            if let Some(row) = &self.row {
                hub.prompt_update(row, &json!({"phase": "checking", "error": null}));
            }
        }
        if let Some(asking) = self.asking.take() {
            asking.reply.ok(answer);
        }
        Ok(())
    }

    pub(super) fn dismiss(&mut self, hub: &Hub) {
        self.end(hub, CmdError::canceled("the question was dismissed".into()));
    }

    pub(super) fn refuse(&mut self, hub: &Hub) {
        self.end(hub, CmdError::denied("the answer was no".into()));
    }

    fn end(&mut self, hub: &Hub, why: CmdError) {
        self.remove_row(hub);
        self.passphrase_answered = false;
        self.failed = 0;
        if let Some(asking) = self.asking.take() {
            asking.reply.err(why);
        }
    }

    fn remove_row(&mut self, hub: &Hub) {
        if let Some(row) = self.row.take() {
            hub.prompt_remove(&row);
        }
    }
}

fn answer_to(expects: Expects, text: Option<&str>) -> Result<Value, CmdError> {
    if expects == Expects::GoAhead {
        return Ok(json!({}));
    }
    let Some(passphrase) = text else {
        return Err(CmdError::bad_request("text: the passphrase".into()));
    };
    if passphrase.is_empty() && expects == Expects::Passphrase {
        return Err(CmdError::bad_request("the passphrase is empty".into()));
    }
    if passphrase.contains(REFUSED_IN_A_PASSPHRASE) {
        return Err(CmdError::bad_request(
            "a passphrase is one line of text".into(),
        ));
    }
    Ok(json!({"text": passphrase}))
}
