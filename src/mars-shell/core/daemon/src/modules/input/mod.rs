mod applying;
mod asked;
mod catalog;
mod copilot_key;
mod devices;
mod hotplug;
mod hyprland;
mod keyboard;
mod letters;
mod runner;
mod shared_layout;
mod shown_key;
mod state;
mod swapped;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, Module};
use runner::Runner;

pub use copilot_key::CopilotKey;
pub use keyboard::layout_switch_combos;

const TOPIC: &str = "input";
const COPILOT_PRESS: &str = "input.copilot_press";
pub const MODULE: &str = "input";
pub const HYPRLAND_RELOADED: &str = "input.hyprland_reloaded";
pub const LAYOUT_SWITCHED: &str = "input.layout_switched";
pub const KEY_SHOWN: &str = "input.key_shown";

pub struct Input;

impl Module for Input {
    fn id(&self) -> &'static str {
        MODULE
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (TOPIC.into(), Kind::State),
            (COPILOT_PRESS.into(), Kind::State),
        ]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Runner::start(ctx).await.run().await })
    }
}
