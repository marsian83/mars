mod acts;
pub(super) mod awake;
mod files;
#[cfg(test)]
mod goldens;
mod jump;
mod link;
mod paths;
mod popup;
mod publishing;
mod remotes;
mod scanning;
mod session;
pub(super) mod text;
mod view;
mod watcher;
mod windows;

use mars_core_proto::Kind;

use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use crate::modules::notify::Quieters;
use scanning::unseen;
use watcher::Watcher;

pub(super) struct Claude(pub(super) Quieters);

impl Module for Claude {
    fn id(&self) -> &'static str {
        "claude"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("claude.sessions".into(), Kind::List),
            ("claude.summary".into(), Kind::State),
            ("claude.popup".into(), Kind::State),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        let quieters = self.0.clone();
        Box::pin(async move { Box::pin(Watcher::new(ctx, &quieters)?.run()).await })
    }
}
