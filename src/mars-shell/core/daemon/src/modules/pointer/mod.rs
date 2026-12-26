mod applying;
mod build_claim;
mod building;
mod catalog;
mod choice;
mod fetching;
mod hex_colour;
mod importing;
mod installed_folders;
mod installing;
mod local;
mod look;
mod pictures;
mod places;
mod profile;
mod redrawing;
mod replacing;
mod runner;
mod switching;
#[cfg(test)]
mod tests;
mod trying;
mod unpacking;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
pub use importing::{STAGE_POINTER, stage_pointer};
pub use profile::{profile_choice, profile_entries};
use runner::{Runner, TOPIC};

const TRY_TIMEOUT: Duration = Duration::from_mins(5);
const PICTURES_TIMEOUT: Duration = Duration::from_mins(2);

pub struct Pointer;

impl Module for Pointer {
    fn id(&self) -> &'static str {
        "pointer"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        Some(match verb {
            "pointer.choose" => return None,
            "pointer.try" | "pointer.import" => TRY_TIMEOUT,
            "pointer.pictures" => PICTURES_TIMEOUT,
            _ => DEFAULT_COMMAND_TIMEOUT,
        })
    }

    fn latest_key(&self, verb: &str, _args: &Value) -> Option<String> {
        match verb {
            "pointer.pictures" => None,
            _ => Some(verb.to_string()),
        }
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Box::pin(Runner::start(ctx).await?.run()).await })
    }
}
