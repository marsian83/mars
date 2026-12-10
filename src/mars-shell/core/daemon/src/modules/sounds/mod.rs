mod catalog;
mod choice;
mod commands;
mod events;
mod fetching;
mod folder;
mod player;
mod preview;
mod runner;
#[cfg(test)]
mod tests;
mod usb;
#[cfg(test)]
mod variant_tests;
mod volumes;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use runner::Runner;

pub use events::is_event;
pub use player::SYSTEM_SOUND_PROPERTY;

const APPLY_TIMEOUT: Duration = Duration::from_mins(5);
const PREVIEW_TIMEOUT: Duration = Duration::from_mins(2);

pub struct Sounds;

impl Module for Sounds {
    fn id(&self) -> &'static str {
        "sounds"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("sounds.catalog".into(), Kind::State),
            ("sounds".into(), Kind::State),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        Some(match verb {
            "sounds.theme" | "sounds.pick" => APPLY_TIMEOUT,
            "sounds.preview" => PREVIEW_TIMEOUT,
            _ => DEFAULT_COMMAND_TIMEOUT,
        })
    }

    fn latest_key(&self, verb: &str, args: &Value) -> Option<String> {
        match verb {
            "sounds.play" | "sounds.front" => None,
            "sounds.pick" => Some(format!("{verb}/{}", args["event"])),
            "sounds.volume" => Some(format!("{verb}/{}", args["group"])),
            _ => Some(verb.to_string()),
        }
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Runner::start(ctx).await?.run().await })
    }
}
