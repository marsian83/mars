mod acts;
mod codes;
mod commands;
mod finds;
mod language;
mod ocr;
mod paragraphs;
mod picture;
mod resample;
mod screen_translation;
mod sections;
mod selection;
mod session;
mod shot;
mod translate;
mod word_moves;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use session::Lens as Session;

pub struct Lens;

impl Module for Lens {
    fn id(&self) -> &'static str {
        "lens"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        [
            session::TOPIC,
            session::WORDS_TOPIC,
            session::CODES_TOPIC,
            session::OVERLAY_TOPIC,
        ]
        .into_iter()
        .map(|topic| (topic.into(), Kind::State))
        .collect()
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(Session::run(ctx))
    }
}
