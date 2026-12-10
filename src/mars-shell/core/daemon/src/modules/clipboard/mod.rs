mod child;
#[cfg(test)]
mod goldens;
mod history;
mod items;
mod output;
mod picker;
mod swatch;
mod thumbnail;

use mars_core_proto::Kind;

use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;
use picker::Picker;

pub struct Clipboard;

impl Module for Clipboard {
    fn id(&self) -> &'static str {
        "clipboard"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("clipboard".into(), Kind::State),
            ("clipboard.items".into(), Kind::List),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Picker::new(ctx).run().await })
    }
}
