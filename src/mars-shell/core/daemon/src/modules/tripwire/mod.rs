mod asked;
mod change;
mod meaning;
mod serving;
#[cfg(test)]
mod tests;

use crate::module::{BoxFuture, Ctx, Module};
use serving::Serving;

pub(super) struct Tripwire;

impl Module for Tripwire {
    fn id(&self) -> &'static str {
        "tripwire"
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Serving::new(ctx).run().await })
    }
}
