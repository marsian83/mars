pub(crate) mod access;
mod details;
pub(crate) mod ownership;
pub(crate) mod permissions;
pub(crate) mod request;
mod serving;
mod size_walk;
mod sizing;
#[cfg(test)]
mod tests;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use serving::Serving;

pub struct Props;

impl Module for Props {
    fn id(&self) -> &'static str {
        "props"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![("props.size/*".to_string(), Kind::State)]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (verb != "props.permissions").then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(Serving::new(ctx).run())
    }
}
