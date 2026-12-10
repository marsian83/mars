mod bindings;
mod changed;
mod commands;
mod drag;
mod gesture;
#[cfg(test)]
mod goldens;
mod key_combo;
mod layout;
pub(super) mod monitor;
mod overview;
mod pinch;
pub(super) mod plugins;
mod rows;
mod shortcuts;
mod slots;
pub(super) mod socket;
mod strip;
mod swipe;
mod window_opacity;

use std::time::Duration;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use super::bar;
use crate::module::BoxFuture;
use crate::module::Ctx;
use crate::module::Module;

pub(super) use key_combo::KeyCombo;
use layout::Layout;
use shortcuts::Shortcuts;
pub(super) use socket::query;

const RECONNECT_AFTER: Duration = Duration::from_secs(2);

pub(super) struct Hypr;

impl Module for Hypr {
    fn id(&self) -> &'static str {
        "hypr"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            ("hypr.workspaces".into(), Kind::List),
            ("hypr.monitors".into(), Kind::List),
            ("hypr.active".into(), Kind::State),
            ("hypr.bar/*".into(), Kind::List),
            (drag::TOPIC.into(), Kind::State),
            (pinch::TOPIC.into(), Kind::State),
            (plugins::TOPIC.into(), Kind::State),
            (swipe::TOPIC.into(), Kind::Stream),
        ]
    }

    fn latest_key(&self, verb: &str, _args: &Value) -> Option<String> {
        let each_counts = verb == "hypr.move_window"
            || verb == commands::SCROLL_STRIP
            || shortcuts::VERBS.contains(&verb);
        (!each_counts).then(|| verb.to_string())
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut last_error = String::new();
            let mut tasks = JoinSet::new();
            let mut layout = Layout::new(Shortcuts::started(&mut tasks, &ctx));
            let mut bar_changes = ctx.hub.follow(&[bar::TOPIC]);
            loop {
                match socket::events().await {
                    Ok(stream) => {
                        last_error.clear();
                        layout.follow(&ctx, stream, &mut bar_changes).await;
                        log::info!("Hyprland's event socket closed; trying again in 2 s");
                    }
                    Err(error) => {
                        ctx.state(plugins::TOPIC, json!({}));
                        let error = error.to_string();
                        if error != last_error {
                            log::warn!("Hyprland: {error}");
                            last_error = error;
                        }
                    }
                }
                let wait = tokio::time::sleep(RECONNECT_AFTER);
                tokio::pin!(wait);
                loop {
                    tokio::select! {
                        () = &mut wait => break,
                        cmd = ctx.cmd() => layout.command(&ctx, cmd),
                    }
                }
            }
        })
    }
}
