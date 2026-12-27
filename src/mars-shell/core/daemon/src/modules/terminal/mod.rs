mod at_start;
mod bash_file;
mod choices;
mod commands;
mod fish_files;
mod ghostty_file;
mod ghostty_values;
mod missing_lines;
mod names;
mod offered;
mod own_files;
mod own_ghostty;
mod own_prompt;
mod own_values;
mod page;
mod shell;
mod values;

use mars_core_proto::Kind;
use serde_json::Value;

use crate::module::{BoxFuture, Ctx, Module};
use crate::util::inotify::{Inotify, dir_changes};
use missing_lines::{GhosttyLoads, MissingLines};
use page::Page;

const TOPIC: &str = "terminal";
const PROMPTS_TOPIC: &str = "terminal.prompts";
const LINES_TOPIC: &str = "terminal.lines";

pub struct Terminal;

impl Module for Terminal {
    fn id(&self) -> &'static str {
        "terminal"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (TOPIC.into(), Kind::State),
            (PROMPTS_TOPIC.into(), Kind::State),
            (LINES_TOPIC.into(), Kind::State),
        ]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut page = Page::new(&ctx.opts.dir);
            let inotify = Inotify::new()?;
            if let Some(lists) = page.lists()
                && let Err(error) = inotify.add(lists, dir_changes())
            {
                log::warn!("{}: {error}", lists.display());
            }
            let followed = |topic| {
                let mut followed = ctx
                    .hub
                    .subscribed(topic)
                    .expect("the module declares its topic before it runs");
                followed.mark_changed();
                followed
            };
            let mut state_followed = followed(TOPIC);
            let mut prompts_followed = followed(PROMPTS_TOPIC);
            let mut lines_followed = followed(LINES_TOPIC);
            let mut missing_lines = MissingLines::default();
            if ctx.acting().is_ok() {
                page.caught_up_at_start().await?;
            }
            loop {
                tokio::select! {
                    changed = state_followed.changed() => {
                        changed?;
                        let followed = *state_followed.borrow_and_update();
                        page.state_followed(&ctx, followed).await?;
                    }
                    changed = prompts_followed.changed() => {
                        changed?;
                        let followed = *prompts_followed.borrow_and_update();
                        page.prompts_followed(&ctx, followed).await?;
                    }
                    changed = lines_followed.changed() => {
                        changed?;
                        let followed = *lines_followed.borrow_and_update();
                        missing_lines.follow(followed);
                        if followed && let Some(found) = missing_lines.published() {
                            ctx.state(LINES_TOPIC, found);
                        }
                    }
                    loads = missing_lines.changed() => {
                        if let Some(found) = missing_lines.published() {
                            ctx.state(LINES_TOPIC, found);
                        }
                        if loads == GhosttyLoads::More && ctx.acting().is_ok() {
                            page.ghostty_loads_more().await?;
                        }
                    }
                    _ = page.own_values.answered() => page.publish_state(&ctx).await?,
                    events = inotify.events() => {
                        events?;
                        page.lists_changed(&ctx).await?;
                    }
                    cmd = ctx.cmd() => page.answer(&ctx, cmd).await?,
                }
            }
        })
    }
}
