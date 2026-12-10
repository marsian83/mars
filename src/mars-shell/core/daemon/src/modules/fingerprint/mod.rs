mod admin_prompts;
mod choices;
mod commands;
mod enrol;
mod enrol_statuses;
mod enrolment;
mod fprintd;
mod heard;
mod lid;
mod names;
mod news;
mod owner;
mod page;
mod prints;
mod reader;
mod refusals;
mod removal;
mod touch_offer;
mod unlock;
mod unlocking;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};

pub use touch_offer::{TouchOffer, offer_touch};

pub struct Fingerprint;

impl Module for Fingerprint {
    fn id(&self) -> &'static str {
        "fingerprint"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (owner::TOPIC.into(), Kind::State),
            (owner::READER_TOPIC.into(), Kind::State),
            (owner::UNLOCK_TOPIC.into(), Kind::State),
            (owner::EVENTS.into(), Kind::Events),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        let asks_a_password = [commands::REMOVE, commands::REMOVE_ALL, commands::SET];
        (!asks_a_password.contains(&verb)).then_some(DEFAULT_COMMAND_TIMEOUT)
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { owner::run(&ctx).await })
    }
}
