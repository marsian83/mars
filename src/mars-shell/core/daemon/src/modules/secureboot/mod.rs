mod firmware;
mod root_half;
mod runner;
mod state;
#[cfg(test)]
mod tests;
mod tracked;
#[cfg(test)]
mod tracked_tests;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use runner::Runner;

pub(super) struct SecureBoot;

impl Module for SecureBoot {
    fn id(&self) -> &'static str {
        "secureboot"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(runner::TOPIC.into(), Kind::State)]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (verb != runner::ENROLL).then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Runner::start(ctx).await?.run().await })
    }
}
