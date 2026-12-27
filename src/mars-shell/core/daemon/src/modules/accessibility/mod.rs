mod apps;
mod change;
mod saving;
mod switch;

use apps::Apps;
use mars_core_proto::Kind;
use serde_json::{Value, json};
use switch::Switch;
use tokio::task::JoinError;

use crate::mailbox::CmdError;
use crate::module::{BoxFuture, Ctx, Module};

pub struct Accessibility;

impl Module for Accessibility {
    fn id(&self) -> &'static str {
        "accessibility"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![Switch::topic()]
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
    let switch = Switch::started(ctx, apps).await?;
    loop {
        let cmd = ctx.cmd().await;
        match cmd.verb.as_str() {
            "accessibility.set" => {
                let done = switch.set(&cmd.args).await;
                cmd.reply.send(done.map(|()| json!({})));
            }
            verb => cmd
                .reply
                .err(CmdError::unknown(format!("no command {verb}"))),
        }
    }
}
