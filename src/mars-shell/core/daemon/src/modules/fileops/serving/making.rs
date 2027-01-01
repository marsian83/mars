use serde_json::Value;
use tokio::time::Instant;

use super::super::admission;
use super::super::archive_edits;
use super::super::commands;
use super::super::job::Request;
use super::super::undo::UndoPlan;
use super::{Finished, Serving};
use crate::mailbox::{Cmd, CmdError, Reply};

pub(super) enum Making {
    Edit(Request),
    Made(Result<commands::Made, CmdError>),
}

impl Serving {
    pub(super) fn answer_making(&mut self, cmd: Cmd, make: fn(&Value) -> Making) {
        if let Err(error) = self.ctx.acting() {
            return cmd.reply.err(error);
        }
        let Cmd { args, reply, .. } = cmd;
        let places = commands::making_places(&args);
        if self.stuck.waits_on(&places) {
            return reply.err(admission::no_answer());
        }
        self.pending.spawn(async move {
            let making = tokio::task::spawn_blocking(move || make(&args));
            let (made, hung) = match admission::answered_unless_stalled(making, &places).await {
                Ok(Ok(Making::Edit(request))) => {
                    return Finished::Edit {
                        reply,
                        request: Box::new(request),
                    };
                }
                Ok(Ok(Making::Made(made))) => (made.map(Box::new), None),
                Ok(Err(_)) => (
                    Err(CmdError::new(
                        "failed",
                        "It couldn't be made: the shell hit an internal error".into(),
                    )),
                    None,
                ),
                Err(hung) => (Err(admission::no_answer()), Some(Box::new(hung))),
            };
            Finished::Made { reply, made, hung }
        });
    }

    pub(super) fn answer_made(&mut self, reply: Reply, made: Result<commands::Made, CmdError>) {
        match made {
            Ok(made) => {
                let token = made.item.clone().and_then(|item| {
                    let plan = UndoPlan {
                        undoes: None,
                        items: vec![item],
                    };
                    self.undo
                        .keep_standalone(made.window.clone(), plan, Instant::now())
                });
                reply.ok(made.reply(token.as_deref()));
            }
            Err(error) => reply.err(error),
        }
    }
}

pub(super) fn making_folder(args: &Value) -> Making {
    match archive_edits::new_folder_request(args) {
        Some(request) => Making::Edit(request),
        None => Making::Made(commands::new_folder(args)),
    }
}
