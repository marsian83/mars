mod choices;
mod focus;
mod ge_offer;
mod key_values;
mod launch_option_files;
mod launch_options;
mod local_config;
mod playing;
mod processes;
mod steam_games;
mod steam_play;
mod transactions;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::mailbox::CmdError;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::DEFAULT_COMMAND_TIMEOUT;
use crate::module::Module;
use ge_offer::GeOffer;
use playing::Playing;
use transactions::Transactions;

pub(super) struct GameMode;

impl Module for GameMode {
    fn id(&self) -> &'static str {
        "gamemode"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(playing::TOPIC.into(), Kind::State)]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        Some(match verb {
            "gamemode.launch_options" => steam_games::REWRITE_TIMEOUT,
            _ => DEFAULT_COMMAND_TIMEOUT,
        })
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut active_window = ctx.hub.follow(&[playing::ACTIVE_WINDOW]);
            let mut transactions = Transactions::watched();
            let mut playing = Playing::start(&ctx).await?;
            let mut ge_offer = GeOffer::default();
            ge_offer.consider(&ctx, playing.installed()).await?;
            loop {
                tokio::select! {
                    _ = active_window.changed_topics() => playing.follow_focus(&ctx).await?,
                    ended = transactions.ended() => {
                        ended?;
                        playing.packages_changed(&ctx).await?;
                        ge_offer.consider(&ctx, playing.installed()).await?;
                    }
                    () = ge_offer.ask_again() => {
                        ge_offer.consider(&ctx, playing.installed()).await?;
                    }
                    Some(ended) = playing.rewriting_ended() => {
                        playing.launch_options_rewritten(&ctx, ended).await?;
                    }
                    cmd = ctx.cmd() => match cmd.verb.as_str() {
                        "gamemode.set" => playing.set(&ctx, cmd).await,
                        "gamemode.launch_options" => playing.rewrite_launch_options(&ctx, cmd).await,
                        "gamemode.recount" => playing.recount(&ctx, cmd).await?,
                        ge_offer::ANSWERED => ge_offer::answer(&ctx, cmd),
                        verb => cmd
                            .reply
                            .err(CmdError::unknown(format!("no command {verb}"))),
                    }
                }
            }
        })
    }
}
