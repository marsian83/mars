mod catalog;
mod choosing;
mod commands;
mod font_kind;
mod install_error;
mod installing;
mod runner;
#[cfg(test)]
mod tests;

use std::time::Duration;

use mars_core_proto::Kind;

use crate::module::{BoxFuture, Ctx, DEFAULT_COMMAND_TIMEOUT, Module};
use crate::modules::theme::settings_file::text_size;
use runner::Runner;

const SET_TIMEOUT: Duration = Duration::from_mins(5);

pub(super) struct Fonts;

impl Module for Fonts {
    fn id(&self) -> &'static str {
        "fonts"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("fonts.catalog".into(), Kind::State),
            ("fonts".into(), Kind::State),
        ]
    }

    fn timeout(&self, verb: &str) -> Option<Duration> {
        match verb {
            "fonts.set" => Some(SET_TIMEOUT),
            "fonts.choose" => None,
            _ => Some(DEFAULT_COMMAND_TIMEOUT),
        }
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move { Runner::start(ctx).await?.run().await })
    }
}
