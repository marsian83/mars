mod burst;
mod chosen;
mod cuts;
mod mixer;
mod player;
mod presses;
mod quiet;
mod sample;
mod sound_card;
mod sound_presses;
mod speaker;
mod voicing;

use serde::Deserialize;
use serde_json::json;

use crate::hub::Hub;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use chosen::Choice;
use chosen::Chosen;
use quiet::Quiet;

pub use burst::Typing;
pub use burst::burst_wav;
pub use cuts::CutId;
pub use cuts::Cuts;
pub use cuts::Role;

const SESSION_TOPIC: &str = "session";
const GAMEMODE_TOPIC: &str = "gamemode";

pub struct Clicks;

impl Module for Clicks {
    fn id(&self) -> &'static str {
        "clicks"
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut followed = ctx.hub.follow(&[SESSION_TOPIC, GAMEMODE_TOPIC]);
            let mut chosen = Chosen::default();
            chosen.set_quiet(quiet(&ctx.hub)).await;
            if !ctx.hub.tell("sounds", "sounds.clicks_started", json!({})) {
                log::debug!("clicks: no sounds module yet; it tells us when it starts");
            }
            loop {
                tokio::select! {
                    cmd = ctx.cmd() => answer(&mut chosen, cmd).await,
                    _ = followed.changed_topics() => chosen.set_quiet(quiet(&ctx.hub)).await,
                }
            }
        })
    }
}

fn quiet(hub: &Hub) -> Quiet {
    Quiet::from_topics(
        hub.get(SESSION_TOPIC).as_ref(),
        hub.get(GAMEMODE_TOPIC).as_ref(),
    )
}

async fn answer(chosen: &mut Chosen, cmd: Cmd) {
    if cmd.verb != "clicks.set" {
        let verb = cmd.verb.clone();
        return cmd
            .reply
            .err(CmdError::unknown(format!("no command {verb}")));
    }
    let choice = match Choice::deserialize(&cmd.args) {
        Ok(choice) => choice,
        Err(error) => return cmd.reply.err(CmdError::bad_request(error.to_string())),
    };
    if choice.lacks_a_press() {
        let error = CmdError::bad_request("press: at least one file".into());
        return cmd.reply.err(error);
    }
    match chosen.choose(choice).await {
        Ok(()) => cmd.reply.ok(json!({})),
        Err(error) => cmd.reply.err(CmdError::unavailable(error.to_string())),
    }
}
