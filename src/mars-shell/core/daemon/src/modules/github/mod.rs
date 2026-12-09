mod account;
mod gh;
mod runner;
mod sign_in;

use mars_core_proto::Kind;

use crate::module::{BoxFuture, Ctx, Module};
use runner::Runner;

pub(super) struct GitHub;

impl Module for GitHub {
    fn id(&self) -> &'static str {
        "github"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(account::TOPIC.into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let runner = Runner::start(ctx).await;
            runner.run().await
        })
    }
}
