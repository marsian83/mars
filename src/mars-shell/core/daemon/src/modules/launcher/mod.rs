mod act;
#[cfg(test)]
mod act_goldens;
mod act_runner;
mod apps;
mod asked_source;
pub(crate) mod calc;
mod collected;
mod extras;
#[cfg(test)]
mod goldens;
mod live;
mod lookup;
mod page_search;
mod pages;
mod places;
mod projects;
mod publishing;
mod query;
mod row;
mod runner;
mod settings;
mod settings_links;
mod shortcuts;
mod shown_results;
mod slow_answers;
mod steam;
mod tabs;
mod things;
mod timer_commands;
mod timer_file;
mod timer_units;
pub(super) mod timers;
pub(super) mod when;
mod zen_tabs;

use mars_core_proto::Kind;
use mars_textmatch as text;

use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use runner::Runner;

pub(super) struct Launcher;

impl Module for Launcher {
    fn id(&self) -> &'static str {
        "launcher"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![("launcher.results".into(), Kind::State)]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Runner::new(ctx).await.run().await })
    }
}
