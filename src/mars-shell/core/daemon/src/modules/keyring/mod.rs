mod active;
mod prompter;
mod properties;
mod row;
mod secret_calls;
mod secret_exchange;
mod serving;

use mars_core_proto::Kind;
use serde_json::json;

use crate::module::{BoxFuture, Ctx, Module};
use serving::{Serving, TOPIC};

pub struct Keyring;

impl Module for Keyring {
    fn id(&self) -> &'static str {
        "keyring"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            if !ctx.opts.may_act(ctx.id) {
                return ctx
                    .observe_only(TOPIC, json!({"prompter": "observing"}))
                    .await;
            }
            Serving::start(ctx).await?.run().await
        })
    }
}
