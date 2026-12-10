use std::io;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tokio::task;

use super::asked::{self, Asked, Row};
use super::change::{self, Change, Choice, Phase};
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
use crate::util::root_socket::{self, Code, READ_WITHIN, RootFailure};
use crate::util::state_file_watch::StateFileWatch;
use crate::util::system_root;

const USERS: &str = "var/lib/mars-tripwire/users";
const PENDING: &str = "pending";
const SOCKET: &str = "run/mars/tripwire.sock";
const PROMPT_KIND: &str = "group.added";
const FAILED: &str = "failed";
const NOT_PENDING: &str = "not-pending";
const NOT_SET_UP_CODE: &str = "not-set-up";
const ANSWER_FIRST: &str = "Answer it first: Confirm or Undo.";
const ALREADY_ANSWERED: &str = "It was already answered.";
const NOT_SET_UP: &str = "This can't be answered yet: run setup.sh.";
const UNANSWERED: &str = "The system didn't answer. Try again.";
const REFUSED: &str = "The system refused the answer.";
const NO_LONGER_WAITING: &str = "This change isn't waiting any more.";
const UNREADABLE: &str = "The system's answer couldn't be read. Try again.";
const NOT_SAVED: &str = "The answer couldn't be saved. Try again.";

enum Heard {
    Changed(io::Result<()>),
    Command(Cmd),
}

pub(super) struct Serving {
    ctx: Ctx,
    root: PathBuf,
    account: PathBuf,
    asked: Asked,
}

impl Serving {
    pub(super) fn new(ctx: Ctx) -> Serving {
        let root = system_root();
        let uid = rustix::process::getuid().as_raw();
        Serving {
            ctx,
            account: root.join(USERS).join(uid.to_string()),
            root,
            asked: Asked::default(),
        }
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        if self.ctx.acting().is_err() {
            return self.ctx.refuse_every_command().await;
        }
        let mut watch = StateFileWatch::new(self.account.clone(), PENDING)?;
        self.follow().await;
        loop {
            let heard = tokio::select! {
                changed = watch.changed() => Heard::Changed(changed),
                cmd = self.ctx.cmd() => Heard::Command(cmd),
            };
            match heard {
                Heard::Changed(changed) => {
                    changed?;
                    self.follow().await;
                }
                Heard::Command(cmd) => self.answer(cmd).await,
            }
        }
    }

    async fn follow(&mut self) {
        let Some(waiting) = read_waiting(&self.account.join(PENDING)).await else {
            return;
        };
        let reconciled = self.asked.reconciled(&waiting);
        for prompt in reconciled.gone {
            self.ctx.hub.prompt_remove(&prompt);
            self.asked.forget(&prompt);
        }
        for change in reconciled.new {
            let fields = asked::fields(&change);
            let prompt = self.ctx.hub.prompt_add(self.ctx.id, PROMPT_KIND, &fields);
            self.asked.add(Row {
                prompt,
                change,
                phase: Phase::Asking,
            });
        }
    }

    async fn answer(&mut self, cmd: Cmd) {
        match cmd.verb.as_str() {
            "prompt.answer" => self.answered(cmd).await,
            "prompt.cancel" => self.put_away(cmd),
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
    }

    async fn answered(&mut self, cmd: Cmd) {
        let (prompt, choice) = match asked_row(&cmd.args) {
            Ok(asked) => asked,
            Err(error) => return cmd.reply.err(error),
        };
        let Some(row) = self.asked.row(&prompt) else {
            return cmd
                .reply
                .err(CmdError::not_found(format!("no prompt {prompt}")));
        };
        if !row.phase.is_waiting() {
            return cmd
                .reply
                .err(CmdError::bad_request(ALREADY_ANSWERED.into()));
        }
        let change = row.change.clone();
        self.show_phase(&prompt, choice.while_asking_root(), json!({"error": null}));
        match self.told_root(choice, &change).await {
            Ok(()) => {
                let phase = choice.answered();
                self.show_phase(&prompt, phase, asked::answered_fields(phase));
                cmd.reply.ok(json!({}));
            }
            Err(failure) => {
                let error = refusal(&failure, choice, &change);
                self.show_phase(&prompt, Phase::Failed, json!({"error": error.msg}));
                cmd.reply.err(error);
                if failure.code() == Some(Code::Refused(NOT_PENDING)) {
                    self.follow().await;
                }
            }
        }
    }

    fn put_away(&mut self, cmd: Cmd) {
        let Some(prompt) = cmd.args.get("id").and_then(Value::as_str) else {
            return cmd
                .reply
                .err(CmdError::bad_request("id: the prompt's id".into()));
        };
        let Some(phase) = self.asked.row(prompt).map(|row| row.phase) else {
            return cmd
                .reply
                .err(CmdError::not_found(format!("no prompt {prompt}")));
        };
        if phase.is_answered() {
            self.asked.forget(prompt);
        } else if phase == Phase::Failed {
            self.asked.set_aside(prompt);
        } else {
            return cmd.reply.err(CmdError::bad_request(ANSWER_FIRST.into()));
        }
        self.ctx.hub.prompt_remove(prompt);
        cmd.reply.ok(json!({}));
    }

    fn show_phase(&mut self, prompt: &str, phase: Phase, mut change: Value) {
        change["phase"] = json!(phase.wire());
        self.asked.set_phase(prompt, phase);
        self.ctx.hub.prompt_update(prompt, &change);
    }

    async fn told_root(&self, choice: Choice, change: &Change) -> Result<(), RootFailure> {
        let socket = self.root.join(SOCKET);
        let request = format!("{} {}", choice.word(), change.group);
        let told = task::spawn_blocking(move || root_socket::told(&socket, &request, READ_WITHIN))
            .await
            .unwrap_or(Err(RootFailure::Unanswered))?;
        if told == choice.answered().wire() {
            return Ok(());
        }
        Err(RootFailure::Refused(told))
    }
}

fn asked_row(args: &Value) -> Result<(String, Choice), CmdError> {
    let prompt = args
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::bad_request("id: the prompt's id".into()))?;
    let choice = args
        .get("choice")
        .and_then(Value::as_str)
        .and_then(Choice::named)
        .ok_or_else(|| CmdError::bad_request("choice: confirm or undo".into()))?;
    Ok((prompt.to_string(), choice))
}

async fn read_waiting(pending: &Path) -> Option<Vec<Change>> {
    let text = match tokio::fs::read_to_string(pending).await {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => {
            log::warn!("tripwire: {}: {error}", pending.display());
            return None;
        }
    };
    change::waiting(&text)
        .map_err(|error| {
            log::warn!(
                "tripwire: {} isn't a list of changes: {error}",
                pending.display()
            );
        })
        .ok()
}

fn refusal(failure: &RootFailure, choice: Choice, change: &Change) -> CmdError {
    match failure.code() {
        Some(Code::Refused(NOT_PENDING)) => CmdError::new(FAILED, NO_LONGER_WAITING.into()),
        Some(Code::Refused(NOT_SET_UP_CODE)) => CmdError::unavailable(NOT_SET_UP.into()),
        Some(Code::Refused(_)) => CmdError::denied(REFUSED.into()),
        Some(Code::Failed(_)) => CmdError::new(FAILED, not_done(choice, change)),
        None if failure.is_not_set_up() => CmdError::unavailable(NOT_SET_UP.into()),
        None => match failure {
            RootFailure::Refused(_) => CmdError::new(FAILED, UNREADABLE.into()),
            RootFailure::Io(_) | RootFailure::Unanswered => {
                CmdError::new(FAILED, UNANSWERED.into())
            }
        },
    }
}

fn not_done(choice: Choice, change: &Change) -> String {
    match choice {
        Choice::Confirm => NOT_SAVED.into(),
        Choice::Undo => format!(
            "Your account couldn't be taken out of “{}”. Try again.",
            change.group
        ),
    }
}
