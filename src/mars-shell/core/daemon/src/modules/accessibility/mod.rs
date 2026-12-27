mod apps;
mod change;
mod flashes;
mod saving;
mod switch;

use std::future;

use apps::Apps;
use mars_core_proto::Kind;
use serde_json::{Value, json};
use switch::Switch;
use tokio::task::JoinError;
use tokio::time::{self, Instant};

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};

pub struct Accessibility;

impl Module for Accessibility {
    fn id(&self) -> &'static str {
        "accessibility"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        Switch::topics()
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let apps = Apps::of_this_person();
            tokio::select! {
                failed = commands(&ctx, &apps) => failed?,
                () = apps.kept_in_step() => {}
            }
            Ok(())
        })
    }
}

async fn commands(ctx: &Ctx, apps: &Apps) -> Result<(), JoinError> {
    let mut switch = Switch::started(ctx, apps).await?;
    loop {
        let next_ring = switch.next_ring();
        tokio::select! {
            cmd = ctx.cmd() => answer(&mut switch, cmd).await,
            () = until(next_ring) => switch.flash(),
        }
    }
}

async fn until(due: Option<Instant>) {
    match due {
        Some(due) => time::sleep_until(due).await,
        None => future::pending().await,
    }
}

async fn answer(switch: &mut Switch<'_>, cmd: Cmd) {
    let from_a_module = cmd.from.role.is_none();
    let done = match cmd.verb.as_str() {
        "accessibility.set" => switch.set(&cmd.args).await,
        "accessibility.flash" if from_a_module => {
            switch.flash();
            Ok(())
        }
        "accessibility.ring" if from_a_module => switch.ring(&cmd.args),
        verb => Err(CmdError::unknown(format!("no command {verb}"))),
    };
    cmd.reply.send(done.map(|()| json!({})));
}
