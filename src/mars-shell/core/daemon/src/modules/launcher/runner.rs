use std::collections::VecDeque;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;

use super::collected::Collected;
use super::collected::collect;
use super::collected::thing_json;
use super::live;
use super::page_search::PageAnswer;
use super::page_search::PageSearch;
use super::pages;
use super::query;
use super::row::Row;
use super::shown_results::ShownResults;
use super::slow_answers::LookedUp;
use super::slow_answers::QalcAnswer;
use super::slow_answers::SlowAnswer;
use super::slow_answers::SlowQuery;
use super::timer_commands;
use super::timer_commands::Timekeeper;
use super::zen_tabs;
use super::zen_tabs::OpenTabs;
use super::zen_tabs::TabsArrived;
use crate::hub::Follower;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::util;
use mars_fetch::http;
use mars_fetch::http::Http;

const MODULES: &str = "core.modules";
const SLOW_AFTER_TYPING_STOPS: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SlowSide {
    Pending,
    Settled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Selection {
    Keep,
    KeepUnlessNewFirst,
    Reset,
}

pub(super) struct Runner {
    pub(super) ctx: Ctx,
    pub(super) collected: Collected,
    pub(super) tz: TimeZone,
    pub(super) generation: i64,
    pub(super) text: String,
    pub(super) slow_rows: Vec<Row>,
    pub(super) pages: PageSearch,
    pub(super) tabs: OpenTabs,
    pub(super) slow_at: Option<Instant>,
    pub(super) qalc: Option<PathBuf>,
    pub(super) qalc_answers: VecDeque<QalcAnswer>,
    pub(super) http: Arc<dyn Http>,
    pub(super) looked_up: VecDeque<LookedUp>,
    pub(super) slow_busy: bool,
    pub(super) slow_next: Option<SlowQuery>,
    pub(super) answers_sender: UnboundedSender<SlowAnswer>,
    pub(super) answers: UnboundedReceiver<SlowAnswer>,
    pub(super) shown: bool,
    pub(super) follower: Follower,
    pub(super) slow_side: SlowSide,
    pub(super) results: ShownResults,
    pub(super) timekeeper: Timekeeper,
    notify_start: Option<u64>,
}

impl Runner {
    pub(super) async fn new(ctx: Ctx) -> Runner {
        let qalc = ctx.acting().ok().and_then(|()| util::which("qalc"));
        let follower = ctx.hub.follow(&live::TOPICS.map(|(topic, _)| topic));
        let mut collected = collect(&ctx).await;
        let pages = PageSearch::new(collected.zen.take());
        let tabs = OpenTabs::new(zen_tabs::tabs_folder(ctx.opts.profile));
        let (answers_sender, answers) = mpsc::unbounded_channel();
        let timekeeper = Timekeeper::new(ctx.hub.clone(), ctx.opts.dir.clone());
        if ctx.acting().is_ok() {
            let rearming = timekeeper.clone();
            ctx.spawn(async move { rearming.rearm().await });
        }
        Runner {
            timekeeper,
            ctx,
            collected,
            follower,
            slow_side: SlowSide::Settled,
            results: ShownResults::default(),
            tz: TimeZone::system(),
            generation: 0,
            text: String::new(),
            slow_rows: vec![],
            pages,
            tabs,
            slow_at: None,
            qalc,
            qalc_answers: VecDeque::new(),
            http: Arc::from(http::from_env()),
            looked_up: VecDeque::new(),
            slow_busy: false,
            slow_next: None,
            answers_sender,
            answers,
            shown: false,
            notify_start: None,
        }
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let mut shown_rx = self.ctx.shown();
        self.shown = shown_rx.borrow().contains("launcher");
        let mut modules = self.ctx.hub.follow(&[MODULES]);
        self.follow_notify();
        self.publish(SlowSide::Settled, Selection::Reset);
        loop {
            tokio::select! {
                cmd = self.ctx.cmd() => self.command(cmd),
                () = util::sleep_until(self.slow_at) => {
                    self.slow_at = None;
                    self.ask_slow(SlowQuery { generation: self.generation, text: self.text.clone() });
                }
                Some(answer) = self.answers.recv() => self.got_slow(answer),
                Some(answer) = self.pages.answers.recv() => self.got_pages(answer),
                Some(arrived) = self.tabs.arrived.recv() => self.got_tabs(arrived),
                _ = modules.changed_topics() => self.follow_notify(),
                changed_topics = self.follower.changed_topics() => {
                    if self.shown {
                        self.refresh_things(&changed_topics);
                    }
                }
                changed = shown_rx.changed() => {
                    changed?;
                    let now_shown = shown_rx.borrow().contains("launcher");
                    if now_shown && !self.shown {
                        self.opened().await;
                    }
                    if !now_shown && self.shown {
                        self.pages.close();
                        self.tabs.close();
                    }
                    self.shown = now_shown;
                }
            }
        }
    }

    async fn opened(&mut self) {
        self.collected = collect(&self.ctx).await;
        self.pages.reopen(self.collected.zen.take());
        self.tabs.close();
        self.text.clear();
        self.slow_rows.clear();
        self.publish(SlowSide::Settled, Selection::Reset);
    }

    fn command(&mut self, cmd: Cmd) {
        match cmd.verb.as_str() {
            "launcher.query" => {
                self.query(&cmd.args);
                cmd.reply.ok(json!({}));
            }
            "launcher.activate" => {
                let answer = self.ctx.acting().and_then(|()| self.activate(&cmd.args));
                cmd.reply.send(answer);
            }
            timer_commands::RING_CLOSED if cmd.from.role.is_some() => {
                let message = format!("{} is core's own", timer_commands::RING_CLOSED);
                cmd.reply.err(CmdError::denied(message));
            }
            verb if timer_commands::VERBS.contains(&verb) => self.keep_time(cmd),
            zen_tabs::FOCUS_TAB => self.switch_to_tab(cmd),
            "launcher.things" => {
                let rows: Vec<Value> = self.collected.index.things.iter().map(thing_json).collect();
                cmd.reply.ok(json!({"things": rows}));
            }
            other => {
                let message = format!("no command {other}");
                cmd.reply.err(CmdError::unknown(message));
            }
        }
    }

    fn follow_notify(&mut self) {
        let modules = self.ctx.hub.get(MODULES).unwrap_or_default();
        let start = modules
            .as_array()
            .into_iter()
            .flatten()
            .find(|module| module["id"] == "notify" && module["status"] == "running")
            .and_then(|module| module["restarts"].as_u64());
        if start.is_some() && start != self.notify_start {
            let timekeeper = self.timekeeper.clone();
            self.ctx
                .spawn(async move { timekeeper.show_all_again().await });
        }
        self.notify_start = start;
    }

    fn keep_time(&self, cmd: Cmd) {
        if let Err(denied) = self.ctx.acting() {
            cmd.reply.err(denied);
            return;
        }
        let timekeeper = self.timekeeper.clone();
        self.ctx.spawn(async move {
            let answer = timekeeper.answer(&cmd.verb, &cmd.args).await;
            cmd.reply.send(answer);
        });
    }

    fn switch_to_tab(&self, cmd: Cmd) {
        if let Err(denied) = self.ctx.acting() {
            cmd.reply.err(denied);
            return;
        }
        let Some(folder) = self.tabs.folder().map(Path::to_path_buf) else {
            cmd.reply.err(CmdError::unavailable(
                "no folder for the browsers' sockets".into(),
            ));
            return;
        };
        let hub = self.ctx.hub.clone();
        self.ctx.spawn(async move {
            let answer = zen_tabs::switch_to(hub, folder, cmd.args.clone()).await;
            cmd.reply.send(answer);
        });
    }

    fn query(&mut self, args: &Value) {
        self.generation = args
            .get("gen")
            .and_then(Value::as_i64)
            .unwrap_or(self.generation + 1);
        self.text = args
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.slow_rows.clear();
        let slow_side = if query::wants_slow(&self.text) {
            self.slow_at = Some(Instant::now() + SLOW_AFTER_TYPING_STOPS);
            SlowSide::Pending
        } else {
            self.slow_at = None;
            SlowSide::Settled
        };
        self.pages.ask(&self.ctx, self.generation, &self.text);
        if pages::wanted_for(&self.text) {
            if !self.shown {
                self.tabs.close();
            }
            self.tabs.ask_once(&self.ctx);
        }
        self.publish(slow_side, Selection::Reset);
    }

    fn got_tabs(&mut self, arrived: TabsArrived) {
        self.tabs.take(arrived);
        if pages::wanted_for(&self.text) {
            self.publish(self.slow_side_now(), Selection::KeepUnlessNewFirst);
        }
    }

    fn got_pages(&mut self, answer: PageAnswer) {
        let current = self
            .pages
            .arrived(&self.ctx, answer, self.generation, self.shown);
        if current {
            self.publish(self.slow_side_now(), Selection::KeepUnlessNewFirst);
        }
    }

    pub(super) fn slow_side_now(&self) -> SlowSide {
        if self.slow_side == SlowSide::Pending || self.slow_at.is_some() {
            SlowSide::Pending
        } else {
            SlowSide::Settled
        }
    }
}
