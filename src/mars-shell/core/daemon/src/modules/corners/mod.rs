mod commands;
mod defaults;
mod level;
mod runner;
mod shown;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, Module};

const TOPIC: &str = "corners";

pub(super) struct Corners;

impl Module for Corners {
    fn id(&self) -> &'static str {
        "corners"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(runner::run(ctx))
    }
}
