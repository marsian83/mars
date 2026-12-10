mod capture;
mod capture_folder;
mod capturing;
mod choice;
mod clip;
mod commands;
mod control;
mod finishing;
mod flag;
mod in_use;
mod knob;
mod loopback_users;
mod old_settings;
mod picture;
mod presets;
mod requests;
mod runner;
mod snapshot;
mod usage;
mod use_board;
mod use_watch;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, Module};
use runner::Runner;

pub(super) struct Camera;

impl Module for Camera {
    fn id(&self) -> &'static str {
        "camera"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (runner::TOPIC.into(), Kind::State),
            (runner::IN_USE_TOPIC.into(), Kind::State),
        ]
    }

    fn latest_key(&self, verb: &str, args: &Value) -> Option<String> {
        if verb != "camera.set" {
            return None;
        }
        let mut keys: Vec<&str> = args
            .get(commands::VALUES_ARG)
            .and_then(Value::as_object)
            .map(|values| values.keys().map(String::as_str).collect())
            .unwrap_or_default();
        for key in commands::set_args_beside_values() {
            if args.get(key).is_some() {
                keys.push(key);
            }
        }
        Some(format!("{verb} {}", keys.join(",")))
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Runner::start(ctx).await?.run().await })
    }
}
