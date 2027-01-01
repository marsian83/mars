mod activation;
mod adopting;
mod arguments;
mod chosen_terminal;
mod launches;
mod opening;
mod planning;
mod request;
mod running_terminal;
mod starting;
mod terminal_folder;

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::handlers::ChosenTerminal;
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::accounts;
use adopting::adopt;
use chosen_terminal::in_chosen_terminal;
use opening::open;
use planning::plan;
use request::{Asked, Program, Request};
use starting::start_all;

pub use launches::new_window_action;
pub use starting::start_in_background;

pub struct Spawn;

impl Module for Spawn {
    fn id(&self) -> &'static str {
        "spawn"
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let terminal = Arc::new(Mutex::new(ChosenTerminal::default()));
            loop {
                let cmd = ctx.cmd().await;
                handle(&ctx, cmd, &terminal);
            }
        })
    }
}

fn handle(ctx: &Ctx, cmd: Cmd, terminal: &Arc<Mutex<ChosenTerminal>>) {
    if !cmd.verb.starts_with("spawn.") {
        let verb = &cmd.verb;
        return cmd
            .reply
            .err(CmdError::unknown(format!("no command {verb}")));
    }
    if let Err(error) = ctx.acting() {
        return cmd.reply.err(error);
    }
    let asked = match plan(&cmd.verb, &cmd.args, accounts::users_shell) {
        Ok(asked) => asked,
        Err(error) => return cmd.reply.err(error),
    };
    let hub = ctx.hub.clone();
    let terminal = Arc::clone(terminal);
    ctx.spawn(async move {
        let started = match asked {
            Asked::Start(request) => {
                let request = in_chosen_terminal(request, terminal).await;
                start_all(&hub, request).await
            }
            Asked::Open { uri, token, offer } => open(&hub, uri, token, offer).await,
            Asked::Adopt(adoption) => adopt(adoption).await,
        };
        cmd.reply.send(started.map(|()| json!({})));
    });
}

pub async fn open_as_app(hub: &Hub, uri: &str, token: Option<String>) -> Result<(), CmdError> {
    open(hub, uri.to_string(), token, true).await
}

pub async fn start_app_with_files(
    hub: &Hub,
    desktop_id: &str,
    files: &[String],
    token: Option<&str>,
) -> Result<(), CmdError> {
    let request = Request {
        program: Program::Entry {
            id: desktop_id.to_string(),
            action: None,
            parameter: None,
            files: files.to_vec(),
        },
        cwd: None,
        token: token.map(String::from),
        from: None,
        place: None,
    };
    start_all(hub, request).await
}

pub async fn start_app_action(
    hub: &Hub,
    desktop_id: &str,
    action: Option<&str>,
    token: Option<&str>,
) -> Result<(), CmdError> {
    let request = Request {
        program: Program::Entry {
            id: desktop_id.to_string(),
            action: action.map(String::from),
            parameter: None,
            files: Vec::new(),
        },
        cwd: None,
        token: token.map(String::from),
        from: None,
        place: None,
    };
    start_all(hub, request).await
}

#[cfg(test)]
mod goldens;
