mod backend;
mod badge;

use std::collections::BTreeMap;

use mars_core_proto::Kind;
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::settings::watched::{self, Watched};
use crate::util::state_file_watch::StateFileWatch;
use backend::Backend;

const APP: &str = "store";
const APP_ID: &str = "com.marslinux.store";
const DESKTOP_ID: &str = "com.marslinux.store.desktop";
const LOCK_FILE: &str = "store.pid";
const STATE: &str = "store";
const EVENTS: &str = "store.events";
const BADGE: &str = "store.badge";
const PAGE: &str = "store.page";
const RAISE: &str = "store.raise";
const CLOSE: &str = "store.close";
const JOB: &str = "store.job";
const ACTING_VERBS: [&str; 2] = ["run", "cancel"];

pub(super) struct Store;

impl Module for Store {
    fn id(&self) -> &'static str {
        "store"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        [
            (STATE, Kind::State),
            (EVENTS, Kind::Events),
            (BADGE, Kind::State),
            (PAGE, Kind::State),
            ("store.categories", Kind::State),
            ("store.today", Kind::State),
            ("store.recent", Kind::List),
            ("store.category/*", Kind::List),
            ("store.results", Kind::State),
            ("store.app/*", Kind::State),
            ("store.installed", Kind::State),
            ("store.installed.rows", Kind::List),
            ("store.installed.system", Kind::List),
            (JOB, Kind::State),
        ]
        .into_iter()
        .map(|(name, kind)| (name.to_string(), kind))
        .collect()
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let mut badge = StateFileWatch::new(badge::folder(), badge::FILE)?;
            badge::publish(&ctx, &badge.path()).await;
            let job_follow = ctx
                .hub
                .subscribed(JOB)
                .expect("the module declares its topics before it runs");
            let mut store = Process {
                window: None,
                backend: None,
                open_families: BTreeMap::new(),
                job_follow,
                opens: 0,
            };
            store.keep_backend_while_wanted(&ctx);
            loop {
                tokio::select! {
                    ended = window_ended(&mut store.window), if store.window.is_some() => {
                        log::info!("store ended: {ended}");
                        store.window = None;
                        store.keep_backend_while_wanted(&ctx);
                    }
                    changed = store.job_follow.changed() => {
                        changed?;
                        store.keep_backend_while_wanted(&ctx);
                    }
                    ended = backend_ended(&mut store.backend), if store.backend.is_some() => {
                        store.backend = None;
                        backend::mark_failed(&ctx, &ended);
                    }
                    changed = badge.changed() => {
                        changed?;
                        badge::publish(&ctx, &badge.path()).await;
                    }
                    cmd = ctx.cmd() => store.handle(&ctx, cmd),
                }
            }
        })
    }
}

struct Process {
    window: Option<Watched>,
    backend: Option<Backend>,
    open_families: BTreeMap<String, Value>,
    job_follow: watch::Receiver<bool>,
    opens: u64,
}

#[derive(Clone, Copy)]
enum Wanted {
    Open,
    Close,
    Toggle,
}

async fn window_ended(window: &mut Option<Watched>) -> String {
    match window {
        Some(window) => window.ended().await,
        None => std::future::pending().await,
    }
}

async fn backend_ended(backend: &mut Option<Backend>) -> String {
    match backend {
        Some(backend) => backend.ended().await,
        None => std::future::pending().await,
    }
}

impl Process {
    fn window_running(&mut self, ctx: &Ctx) -> bool {
        if self.window.as_mut().is_some_and(|window| !window.alive()) {
            self.window = None;
        }
        if self.window.is_none() {
            self.window = Watched::adopted(&watched::lock_path(ctx, LOCK_FILE));
        }
        self.window.is_some()
    }

    fn keep_backend_while_wanted(&mut self, ctx: &Ctx) {
        let window = self.window_running(ctx);
        if !window && !*self.job_follow.borrow_and_update() {
            self.close_backend();
            return;
        }
        if self.backend.is_none() {
            match Backend::started(ctx, &self.open_families) {
                Ok(backend) => self.backend = Some(backend),
                Err(error) => return backend::mark_failed(ctx, &error.to_string()),
            }
        }
        if window && let Some(backend) = &mut self.backend {
            backend.show_catalog(ctx);
        }
    }

    fn close_backend(&mut self) {
        if let Some(backend) = self.backend.take() {
            backend.close();
        }
    }

    fn handle(&mut self, ctx: &Ctx, cmd: Cmd) {
        let wanted = match cmd.verb.as_str() {
            "store.open" => Wanted::Open,
            "store.close" => Wanted::Close,
            "store.toggle" => Wanted::Toggle,
            "store.page_taken" => return self.page_taken(ctx, cmd),
            "topic.open" => return self.family_opened(ctx, &cmd.args),
            "topic.close" => return self.family_closed(ctx, &cmd.args),
            _ => return self.ask_backend(ctx, cmd),
        };
        if !matches!(wanted, Wanted::Close) {
            self.name_page(ctx, &cmd.args);
        }
        let answer = self.window_wanted(ctx, wanted);
        self.keep_backend_while_wanted(ctx);
        cmd.reply.send(answer.map(|()| json!({})));
    }

    fn name_page(&mut self, ctx: &Ctx, args: &Value) {
        self.opens += 1;
        let page = args.get("page").and_then(Value::as_str).unwrap_or_default();
        ctx.state(PAGE, json!({ "page": page, "opens": self.opens }));
    }

    fn page_taken(&self, ctx: &Ctx, cmd: Cmd) {
        if cmd.args.get("opens").and_then(Value::as_u64) == Some(self.opens) {
            ctx.state(PAGE, json!({ "page": "", "opens": self.opens }));
        }
        cmd.reply.send(Ok(json!({})));
    }

    fn window_wanted(&mut self, ctx: &Ctx, wanted: Wanted) -> Result<(), CmdError> {
        let running = self.window_running(ctx);
        let event = match (wanted, running) {
            (Wanted::Close, false) => return Ok(()),
            (Wanted::Open | Wanted::Toggle, false) => {
                self.window = Some(Watched::started(ctx, APP, DESKTOP_ID, None)?);
                return Ok(());
            }
            (Wanted::Close, true) => CLOSE,
            (Wanted::Toggle, true) if watched::is_focused(ctx, APP_ID) => CLOSE,
            (Wanted::Open | Wanted::Toggle, true) => RAISE,
        };
        ctx.event(EVENTS, event, json!({}));
        Ok(())
    }

    fn family_opened(&mut self, ctx: &Ctx, args: &Value) {
        let Some(topic) = args.get("topic").and_then(Value::as_str) else {
            return;
        };
        let family_args = args.get("args").cloned().unwrap_or_default();
        if let Some(backend) = &self.backend {
            backend.open(ctx, topic, &family_args);
        }
        self.open_families.insert(topic.to_string(), family_args);
    }

    fn family_closed(&mut self, ctx: &Ctx, args: &Value) {
        let Some(topic) = args.get("topic").and_then(Value::as_str) else {
            return;
        };
        self.open_families.remove(topic);
        if let Some(backend) = &self.backend {
            backend.close_family(ctx, topic);
        }
    }

    fn ask_backend(&mut self, ctx: &Ctx, cmd: Cmd) {
        let Some(op) = cmd.verb.strip_prefix("store.").map(str::to_string) else {
            let error = CmdError::unknown(format!("no command {}", cmd.verb));
            return cmd.reply.err(error);
        };
        if ACTING_VERBS.contains(&op.as_str())
            && let Err(refusal) = ctx.acting()
        {
            return cmd.reply.err(refusal);
        }
        if self.backend.is_none() {
            self.keep_backend_while_wanted(ctx);
        }
        let Some(backend) = &self.backend else {
            let error = CmdError::unavailable("the Store isn't open".to_string());
            return cmd.reply.err(error);
        };
        backend.ask(ctx, &op, cmd);
    }
}
