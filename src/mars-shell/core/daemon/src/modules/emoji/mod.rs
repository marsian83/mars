mod child;
mod data;
mod face;
#[cfg(test)]
mod goldens;
mod one_glyph;
mod output;
mod paths;
mod picker;
mod place;
mod query;
mod stickers;
mod watches;

use mars_core_proto::Kind;

use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use picker::Picker;

pub struct Emoji;

impl Module for Emoji {
    fn id(&self) -> &'static str {
        "emoji"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("emoji.table".into(), Kind::List),
            ("emoji.kaomoji".into(), Kind::List),
            ("emoji.results".into(), Kind::State),
            ("emoji.kitchen".into(), Kind::State),
            ("emoji.mixes/*".into(), Kind::List),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Picker::start(ctx).await?.run().await })
    }
}
