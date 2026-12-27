mod disks;
mod warnings;

use serde_json::json;

use crate::args;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::beat::Beat;
use warnings::Warnings;

const LOOK: &str = "storage.look";
const NOTE_CLOSED: &str = "storage.note_closed";

pub struct Storage {
    beat: Beat,
}

impl Storage {
    #[must_use]
    pub fn new(beat: Beat) -> Storage {
        Storage { beat }
    }
}

impl Module for Storage {
    fn id(&self) -> &'static str {
        "storage"
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        let mut beats = self.beat.follow();
        Box::pin(async move {
            let mut warnings = Warnings::remembered(ctx.clone()).await?;
            loop {
                tokio::select! {
                    () = beats.next() => warnings.look_if_due().await?,
                    cmd = ctx.cmd() => answer(&ctx, &mut warnings, cmd).await?,
                }
            }
        })
    }
}

async fn answer(ctx: &Ctx, warnings: &mut Warnings, cmd: Cmd) -> anyhow::Result<()> {
    let key = args::lenient_text(&cmd.args, "key").unwrap_or_default();
    match cmd.verb.as_str() {
        LOOK => warnings.look_now().await?,
        NOTE_CLOSED if cmd.from.role.is_some() => {
            let error = CmdError::denied(format!("{NOTE_CLOSED} is core's own"));
            cmd.reply.err(error);
            return Ok(());
        }
        NOTE_CLOSED => {
            if args::lenient_text(&cmd.args, "answer").is_some() {
                let (module, verb, args) = warnings.where_a_click_goes(key);
                ctx.hub.tell(module, verb, args);
            }
            warnings.note_closed(key).await?;
        }
        verb => {
            let error = CmdError::unknown(format!("no command {verb}"));
            cmd.reply.err(error);
            return Ok(());
        }
    }
    cmd.reply.ok(json!({}));
    Ok(())
}
