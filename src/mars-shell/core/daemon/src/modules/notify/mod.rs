mod bus;
mod center;
mod choices;
mod choosing;
mod clock;
mod code;
mod commands;
mod desktop_now;
mod first_look;
mod holds;
mod hooked;
mod latest_code;
mod length;
mod markup;
mod night;
pub mod note;
mod note_ids;
mod origin;
mod picture;
mod published;
mod quiet;
mod row;
mod rules;
mod runner;
mod saved;
mod senders;
mod sound_limit;
#[cfg(test)]
mod tests;
mod toasts;
mod unseen;
mod writer;

use mars_core_proto::Kind;

use crate::hooks::Hooks;
use crate::module::{BoxFuture, Ctx, Module};
use runner::Runner;
use writer::Disk;

pub struct Notify {
    hooks: Hooks,
    disk: Disk,
}

impl Notify {
    #[must_use]
    pub fn new(hooks: Hooks) -> Notify {
        Notify {
            hooks,
            disk: Disk::default(),
        }
    }
}

impl Module for Notify {
    fn id(&self) -> &'static str {
        "notify"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (published::LIST_TOPIC.into(), Kind::List),
            (published::TOASTS_TOPIC.into(), Kind::List),
            (published::APPS_TOPIC.into(), Kind::List),
            (published::TOPIC.into(), Kind::State),
            (published::CODE_TOPIC.into(), Kind::State),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        let (hooks, disk) = (self.hooks.clone(), self.disk.clone());
        Box::pin(async move { Runner::start(ctx, hooks, disk).await?.run().await })
    }
}
