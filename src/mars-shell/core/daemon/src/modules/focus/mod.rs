mod app;
mod boosts;
mod focusing;
mod leftovers;
mod user_manager;
mod window;

use std::future;
use std::time::Duration;
use std::time::Instant;

use serde_json::json;
use tokio::time;

use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use focusing::Focusing;

pub use focusing::put_back_before_exit;

const ACTIVE_WINDOW: &str = "hypr.active";
const SWITCHED: &str = "focus.switched";
const LOOK_AGAIN_EVERY: Duration = Duration::from_secs(5);

pub struct Focus;

impl Module for Focus {
    fn id(&self) -> &'static str {
        "focus"
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            if ctx.acting().is_err() {
                loop {
                    answer_unknown(ctx.cmd().await);
                }
            }
            let mut active_window = ctx.hub.follow(&[ACTIVE_WINDOW]);
            let mut focusing = Focusing::start().await?;
            focusing
                .window_changed(ctx.hub.get(ACTIVE_WINDOW).as_ref())
                .await?;
            let mut look_again = time::interval(LOOK_AGAIN_EVERY);
            loop {
                let linger_end = focusing.next_linger_end();
                tokio::select! {
                    _ = active_window.changed_topics() => {
                        focusing.window_changed(ctx.hub.get(ACTIVE_WINDOW).as_ref()).await?;
                    }
                    _ = look_again.tick() => focusing.settle().await?,
                    () = sleep_until(linger_end) => focusing.settle().await?,
                    cmd = ctx.cmd() => {
                        if cmd.verb == SWITCHED {
                            cmd.reply.send(Ok(json!({})));
                            focusing.settle().await?;
                        } else {
                            answer_unknown(cmd);
                        }
                    }
                }
            }
        })
    }
}

async fn sleep_until(end: Option<Instant>) {
    match end {
        Some(end) => time::sleep_until(end.into()).await,
        None => future::pending().await,
    }
}

fn answer_unknown(cmd: Cmd) {
    let error = CmdError::unknown(format!("no command {}", cmd.verb));
    cmd.reply.err(error);
}
