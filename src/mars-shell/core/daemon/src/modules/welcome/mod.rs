mod followed;
mod note;
mod progress;
mod rows;
mod runner;
mod secure_boot_asks;
#[cfg(test)]
mod secure_boot_tests;
mod showing;
#[cfg(test)]
mod tests;
mod trying;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, Module};
use runner::{Runner, TOPIC};

pub(super) use note::things_left;

pub(super) struct Welcome;

impl Module for Welcome {
    fn id(&self) -> &'static str {
        "welcome"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut runner = Runner::start(&ctx).await;
            loop {
                runner.next(&ctx).await;
            }
        })
    }
}
