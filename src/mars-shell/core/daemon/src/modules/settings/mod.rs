mod commands;
mod settings_index;
mod settings_window;
pub(super) mod watched;
pub(super) mod window_process;

use mars_core_proto::Kind;
use mars_textmatch::Typos;
use serde_json::{Value, json};
use tokio::task;

use crate::args;
use crate::hub::Hub;
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
pub(super) use settings_index::SettingsIndex;
pub(super) use settings_index::SettingsLink;
pub(super) use settings_index::Titles;
pub(super) use settings_window::SettingsWindow;
use settings_window::{Seen, WindowState};
use watched::Watched;

const APP_ID: &str = "com.marslinux.settings";
const DESKTOP_ID: &str = "com.marslinux.settings.desktop";
const LOCK_FILE: &str = "settings.pid";
const EVENTS: &str = "settings.events";
const PAGE: &str = "settings.page";
const RAISE: &str = "settings.raise";
const CLOSE: &str = "settings.close";
const RESULTS_SHOWN: usize = 30;

pub(super) struct Settings;

impl Module for Settings {
    fn id(&self) -> &'static str {
        "settings"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![
            (EVENTS.into(), Kind::Events),
            (PAGE.into(), Kind::State),
            (settings_window::TOPIC.into(), Kind::State),
        ]
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut window = Window {
                published: WindowState::published(&ctx.hub),
                ..Window::default()
            };
            window.look_for_one(&ctx);
            loop {
                tokio::select! {
                    biased;
                    ended = window.ended(), if window.watched.is_some() => window.gone(&ctx, &ended),
                    cmd = ctx.cmd() => window.handle(&ctx, cmd),
                }
            }
        })
    }
}

#[derive(Default)]
struct Window {
    watched: Option<Watched>,
    opens: u64,
    published: Option<WindowState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted {
    Open,
    Close,
    Toggle,
}

impl Window {
    async fn ended(&mut self) -> String {
        match &mut self.watched {
            Some(watched) => watched.ended().await,
            None => std::future::pending().await,
        }
    }

    fn look_for_one(&mut self, ctx: &Ctx) {
        self.watched = Watched::adopted(&watched::lock_path(ctx, LOCK_FILE));
        self.publish(ctx);
    }

    fn gone(&mut self, ctx: &Ctx, ended: &str) {
        log::info!("settings ended: {ended}");
        self.watched = None;
        self.publish(ctx);
    }

    fn publish(&mut self, ctx: &Ctx) {
        let seen = match self.watched {
            None => Seen::Closed,
            Some(Watched::Child(_)) => Seen::Started,
            Some(Watched::Adopted { .. }) => Seen::Adopted,
        };
        let window = WindowState::after(self.published, seen);
        self.published = Some(window);
        let started = self.watched.as_ref().and_then(Watched::started_pid);
        ctx.state(settings_window::TOPIC, window.to_value(started));
    }

    fn handle(&mut self, ctx: &Ctx, cmd: Cmd) {
        let wanted = match cmd.verb.as_str() {
            "settings.open" => Wanted::Open,
            "settings.close" => Wanted::Close,
            "settings.toggle" => Wanted::Toggle,
            "settings.save" | "settings.revert" => return ctx.hub.forward("theme", cmd),
            "settings.commands" => return answer_commands(ctx, cmd),
            "settings.search" => return answer_search(ctx, cmd),
            verb => {
                let error = CmdError::unknown(format!("no command {verb}"));
                return cmd.reply.err(error);
            }
        };
        match wanted {
            Wanted::Open => self.name_page(ctx, &cmd.args),
            Wanted::Toggle => forget_row(ctx),
            Wanted::Close => {}
        }
        if self.watched.is_none() {
            self.look_for_one(ctx);
        }
        let running = self.watched.is_some();
        let answer = match (wanted, running) {
            (Wanted::Close, false) => Ok(()),
            (Wanted::Open | Wanted::Toggle, false) => self.started(ctx),
            (Wanted::Open, true) => {
                ctx.event(EVENTS, RAISE, json!({}));
                Ok(())
            }
            (Wanted::Close, true) => {
                ctx.event(EVENTS, CLOSE, json!({}));
                Ok(())
            }
            (Wanted::Toggle, true) => {
                let event = if watched::is_focused(ctx, APP_ID) {
                    CLOSE
                } else {
                    RAISE
                };
                ctx.event(EVENTS, event, json!({}));
                Ok(())
            }
        };
        cmd.reply.send(answer.map(|()| json!({})));
    }

    fn name_page(&mut self, ctx: &Ctx, args: &Value) {
        self.opens += 1;
        let page = args.get("page").and_then(Value::as_str).unwrap_or_default();
        let mut named = json!({ "page": page, "opens": self.opens });
        if let Some(row) = args.get("row").and_then(Value::as_str) {
            named["row"] = json!(row);
        }
        ctx.hub.set_state(PAGE, named);
    }

    fn started(&mut self, ctx: &Ctx) -> Result<(), CmdError> {
        self.watched = Some(Watched::started(ctx, "settings", DESKTOP_ID, None)?);
        self.publish(ctx);
        Ok(())
    }
}

fn answer_search(ctx: &Ctx, cmd: Cmd) {
    let words = match args::text(&cmd.args, "query") {
        Ok(query) => query_words(query),
        Err(error) => return cmd.reply.err(error),
    };
    let hub = ctx.hub.clone();
    ctx.spawn(async move {
        let read = task::spawn_blocking(SettingsIndex::current)
            .await
            .expect("reading the settings index doesn't panic");
        let answer = match read {
            Ok(index) => Ok(json!({ "results": search_results(&index, &words, &hub) })),
            Err(error) => Err(CmdError::unavailable(format!("settings index: {error}"))),
        };
        cmd.reply.send(answer);
    });
}

fn query_words(query: &str) -> Vec<String> {
    mars_textmatch::split(&mars_textmatch::lower(query))
        .into_iter()
        .map(String::from)
        .collect()
}

fn forget_row(ctx: &Ctx) {
    let Some(mut named) = ctx.hub.get(PAGE) else {
        return;
    };
    if named
        .as_object_mut()
        .and_then(|named| named.remove("row"))
        .is_some()
    {
        ctx.hub.set_state(PAGE, named);
    }
}

fn search_results(index: &SettingsIndex, words: &[String], hub: &Hub) -> Vec<Value> {
    index
        .matches(words, Typos::Forgiven, Titles::All, |link| {
            link.listed_on(hub)
        })
        .iter()
        .take(RESULTS_SHOWN)
        .map(|found| {
            json!({
                "page": found.link.page,
                "page_name": found.link.page_name,
                "title": found.link.title,
                "row": found.link.row(),
                "score": found.score,
            })
        })
        .collect()
}

fn answer_commands(ctx: &Ctx, cmd: Cmd) {
    ctx.spawn(async move {
        let answer = commands::read()
            .await
            .map(|groups| json!({ "groups": groups }))
            .map_err(|error| CmdError::new("failed", format!("commands: {error}")));
        cmd.reply.send(answer);
    });
}
