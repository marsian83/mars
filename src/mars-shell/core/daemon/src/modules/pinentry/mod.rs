mod ask;
mod serving;
mod session;
mod text;

use std::time::Duration;

use serde_json::Value;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use serving::{ASK, Serving};

pub struct Pinentry;

impl Module for Pinentry {
    fn id(&self) -> &'static str {
        "pinentry"
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        (verb != ASK).then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            if !ctx.opts.may_act(ctx.id) {
                return ctx.refuse_every_command().await;
            }
            Serving::new(ctx).run().await
        })
    }
}
