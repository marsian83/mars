mod acting;
mod child;
mod cover;
#[cfg(test)]
mod cut_clock_tests;
#[cfg(test)]
mod goldens;
mod hidden;
mod lyrics;
mod lyrics_jobs;
mod lyrics_lookup;
pub(crate) mod mpris;
mod players;
mod publishing;
mod sent_position;
mod shelf;
#[cfg(test)]
mod shelf_tests;
mod sponsor;
mod streams;
mod surfaces;
mod text;
pub(super) mod unicode;
mod view;
mod watcher;
mod wave;

use mars_core_proto::Kind;

use crate::module::{BoxFuture, Ctx, Module};
use watcher::{OFFSET_FILE_NAME, WAVE_TOPIC, Watcher};

pub(super) struct Media;

impl Module for Media {
    fn id(&self) -> &'static str {
        "media"
    }
    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("media.now".into(), Kind::State),
            ("media.players".into(), Kind::List),
            ("media.lyrics".into(), Kind::State),
            (WAVE_TOPIC.into(), Kind::Stream),
        ]
    }
    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Watcher::start(ctx).await?.run().await })
    }
}
