mod current;
mod locales;
mod time_date;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::DEFAULT_COMMAND_TIMEOUT;
use crate::module::Module;
use current::Current;

const PASSWORD_ASKS_AND_LOCALEDEF: Duration = Duration::from_mins(6);

pub struct Region;

impl Module for Region {
    fn id(&self) -> &'static str {
        "region"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(current::TOPIC.into(), Kind::State)]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        Some(match verb {
            "region.set" => PASSWORD_ASKS_AND_LOCALEDEF,
            _ => DEFAULT_COMMAND_TIMEOUT,
        })
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut current = Current::start(&ctx).await?;
            loop {
                tokio::select! {
                    cmd = ctx.cmd() => current.answer(&ctx, cmd).await,
                    Some(done) = current.region_setting.join_next() => {
                        current.region_settled(&ctx, done).await;
                    }
                }
            }
        })
    }
}
