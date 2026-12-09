mod blocked;
mod changes_summary;
mod history_file;
mod places;
mod published;
mod runner;
mod sources;
#[cfg(test)]
mod tests;
mod undo;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use runner::Runner;

pub(super) struct History;

impl Module for History {
    fn id(&self) -> &'static str {
        "history"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(runner::TOPIC.into(), Kind::State)]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (verb != runner::UNDO_TO).then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Runner::start(ctx).run().await })
    }
}
