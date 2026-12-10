mod anchoring;
#[cfg(test)]
mod anchoring_tests;
mod arranging;
mod arrival;
#[cfg(test)]
mod arrival_tests;
mod chains;
mod change;
mod commands;
mod density;
mod device_places;
pub mod device_screen;
mod devices;
pub mod files;
mod geometry;
mod identity;
#[cfg(test)]
mod in_effect_tests;
mod layout;
mod layout_file;
mod machine;
mod monitors_lua;
mod observed;
mod output;
pub mod pointers;
mod rules;
mod screen;
mod smooth_at_login;
#[cfg(test)]
mod tests;
mod things;
mod trial;

use std::future;
use std::io;
use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use crate::modules::settings::SettingsWindow;
use crate::util;
use crate::util::lines::read_line;
use arranging::{Arranging, Events};

pub struct Arrangement;

impl Module for Arrangement {
    fn id(&self) -> &'static str {
        "arrangement"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(things::TOPIC.into(), Kind::State)]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        match verb {
            "arrangement.profile.choose" => None,
            _ => Some(DEFAULT_COMMAND_TIMEOUT),
        }
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let (mut seen, place_rows) = pointers::follow(&ctx);
            let mut arranging = Arranging::start(ctx.clone(), place_rows).await?;
            let mut settings_window = SettingsWindow::followed(&ctx.hub);
            let (chooser, mut chosen) = mpsc::unbounded_channel();
            let mut events: Option<Events> = None;
            let mut line = Vec::new();
            loop {
                let trial_tick = arranging.trial.as_ref().map(|trial| trial.next_tick);
                tokio::select! {
                    got = next_line(&mut events, &mut line) => {
                        if let Ok(true) = got {
                            arranging.heard(&line);
                        } else {
                            events = None;
                            arranging.events_ended();
                        }
                        line.clear();
                    }
                    () = util::sleep_until(arranging.reconnect_at) => {
                        events = arranging.followed().await;
                    }
                    () = util::sleep_until(arranging.settle_at) => arranging.look().await,
                    () = util::sleep_until(trial_tick) => arranging.tick().await,
                    Some(answer) = chosen.recv() => arranging.profile_chosen(answer).await,
                    Some(seen) = seen.recv() => arranging.seen(seen).await,
                    () = settings_window.left_over() => arranging.drop_left_over_trial().await,
                    cmd = ctx.cmd() => arranging.command(cmd, &chooser).await,
                }
            }
        })
    }
}

async fn next_line(events: &mut Option<Events>, line: &mut Vec<u8>) -> io::Result<bool> {
    match events {
        Some(events) => read_line(events, line).await,
        None => future::pending().await,
    }
}
