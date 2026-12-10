mod info;
mod items;
pub mod lookup;
#[cfg(test)]
mod lookup_tests;
mod mount_notice;
mod order;
mod roots;
mod serving;

use mars_core_proto::Kind;

use crate::module::{BoxFuture, Ctx, Module};
use crate::util::trash_news::TrashNews;
use serving::Serving;

pub struct Trash(pub TrashNews);

const FAMILIES: &[(&str, Kind)] = &[
    ("trash.items/*", Kind::List),
    ("trash.summary/*", Kind::State),
];

impl Module for Trash {
    fn id(&self) -> &'static str {
        "trash"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        FAMILIES
            .iter()
            .map(|(name, kind)| ((*name).to_string(), *kind))
            .collect()
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        let news = self.0.follow();
        Box::pin(async move { Serving::new(ctx, news).run().await })
    }
}
