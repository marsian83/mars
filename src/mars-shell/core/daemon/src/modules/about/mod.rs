pub mod hardware;
mod software;

use serde_json::Value;
use serde_json::json;

use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use hardware::Hardware;

const READ: &str = "about.read";

pub struct About;

impl Module for About {
    fn id(&self) -> &'static str {
        "about"
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            loop {
                let cmd = ctx.cmd().await;
                if cmd.verb == READ {
                    cmd.reply.send(facts().await);
                } else {
                    let error = CmdError::unknown(format!("no command {}", cmd.verb));
                    cmd.reply.err(error);
                }
            }
        })
    }
}

async fn facts() -> Result<Value, CmdError> {
    let mut facts = tokio::task::spawn_blocking(local_facts)
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))?;
    facts["mars"] = software::mars_json().await;
    facts["hyprland"] = json!(software::hyprland_version().await);
    Ok(facts)
}

fn local_facts() -> Value {
    let mut facts = Hardware::read().to_json();
    facts["os"] = software::os_json();
    facts["kernel"] = json!(software::kernel_release());
    facts
}
