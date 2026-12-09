mod apply;
mod awake;
mod boost;
mod daemon;
mod events;
#[cfg(test)]
mod goldens;
mod info;
mod profile;
mod reading;
mod render;
mod sleep_culprit;
mod sys;
mod view;
mod watch;
mod watcher;

use mars_core_proto::Kind;

use crate::module::{BoxFuture, Ctx, Module};
#[cfg(test)]
use reading::{Want, read_all};
#[cfg(test)]
use render::{PanelMemory, Rendered, render};
use watcher::Watcher;

const PANEL: &str = "power";

pub(super) struct Power;

impl Module for Power {
    fn id(&self) -> &'static str {
        "power"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("power.battery".into(), Kind::State),
            ("power.mode".into(), Kind::State),
            ("power.limit".into(), Kind::State),
            ("power.firmware".into(), Kind::List),
            ("power.details".into(), Kind::State),
            ("power.cpu".into(), Kind::State),
            ("power.awake".into(), Kind::State),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Watcher::new(ctx).run().await })
    }
}
