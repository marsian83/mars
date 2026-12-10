mod following;
mod root_half;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use following::Following;
use root_half::RootHalf;

pub struct Firewall;

impl Module for Firewall {
    fn id(&self) -> &'static str {
        "firewall"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(following::TOPIC.into(), Kind::State)]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (verb != following::SET).then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Following::new(RootHalf::of_system()).run(&ctx).await })
    }
}
