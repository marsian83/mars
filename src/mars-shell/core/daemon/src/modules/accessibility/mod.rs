mod saving;
mod switch;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use switch::Switch;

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
            let switch = Switch::started(&ctx).await?;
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
        })
    }
}
