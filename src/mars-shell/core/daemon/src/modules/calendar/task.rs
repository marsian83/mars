use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::time::Duration;

use jiff::tz::TimeZone;
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;

use super::acting;
use super::calendars;
use super::clock::local_now;
use super::clock::next_midnight;
use super::commands::adding;
use super::commands::joining;
use super::commands::refreshing;
use super::commands::removing;
use super::day_view::View;
use super::gathered::Gathered;
use super::gathered::read_calendars;
use super::watches::Change;
use super::watches::Watches;
use crate::args;
use crate::hub::Follower;
use crate::mailbox::Cmd;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::util::inotify::Inotify;
use crate::util::machine_zone::REGION_TOPIC;
use crate::util::machine_zone::machine_zone;
use crate::util::send_if_listening;
use crate::util::sleep_until;

const TICK: Duration = Duration::from_secs(1);
const SETTLE: Duration = Duration::from_millis(300);
const RETRY_WATCHES_EVERY: Duration = Duration::from_mins(1);
const REFRESH_EVERY: Duration = Duration::from_mins(10);

pub(super) struct CalendarTask {
    ctx: Ctx,
    region: Follower,
    here: TimeZone,
    view: View,
    inotify: Inotify,
    watches: Watches,
    gathered_tx: UnboundedSender<Gathered>,
    gathered_rx: UnboundedReceiver<Gathered>,
    shown: bool,
    settle_at: Option<Instant>,
    tick_at: Option<Instant>,
    refreshed_at: Option<Instant>,
    midnight_at: Instant,
    retry_watches_at: Instant,
}

impl CalendarTask {
    pub(super) fn new(ctx: Ctx) -> anyhow::Result<CalendarTask> {
        let region = ctx.hub.follow(&[REGION_TOPIC]);
        let here = machine_zone(&ctx.hub);
        let view = View {
            today: local_now(&here).date(),
            loading: true,
            gathered: Gathered {
                zone: here.clone(),
                list: Vec::new(),
                days: BTreeMap::new(),
            },
            open: BTreeSet::new(),
        };
        view.publish(&ctx, &here);
        let inotify = Inotify::new()?;
        let (gathered_tx, gathered_rx) = tokio::sync::mpsc::unbounded_channel();
        Ok(CalendarTask {
            region,
            view,
            watches: Watches::new(&inotify),
            inotify,
            gathered_tx,
            gathered_rx,
            shown: false,
            settle_at: None,
            tick_at: None,
            refreshed_at: None,
            midnight_at: next_midnight(&here),
            retry_watches_at: Instant::now() + RETRY_WATCHES_EVERY,
            here,
            ctx,
        })
    }

    fn publish(&self) {
        self.view.publish(&self.ctx, &self.here);
    }

    fn start_gather(&self) {
        let gathered_tx = self.gathered_tx.clone();
        let here = self.here.clone();
        let today = self.view.today;
        tokio::task::spawn_blocking(move || {
            send_if_listening(&gathered_tx, read_calendars(today, here));
        });
    }

    fn show(&mut self, gathered: Gathered) {
        if gathered.zone == self.here {
            self.view.gathered = gathered;
            self.view.loading = false;
            self.publish();
        }
    }

    fn start_day(&mut self) {
        self.midnight_at = next_midnight(&self.here);
        self.view.today = local_now(&self.here).date();
        self.start_gather();
    }

    fn follow_region(&mut self) {
        let here = machine_zone(&self.ctx.hub);
        if here == self.here {
            self.publish();
        } else {
            self.here = here;
            self.start_day();
        }
    }

    fn refresh_if_due(&mut self) {
        let due = self
            .refreshed_at
            .is_none_or(|at| at.elapsed() >= REFRESH_EVERY);
        if self.shown && due && self.ctx.acting().is_ok() {
            self.refreshed_at = Some(Instant::now());
            tokio::task::spawn_blocking(|| acting::refresh().ok());
        }
    }

    fn next_tick(&self) -> Option<Instant> {
        self.shown.then(|| Instant::now() + TICK)
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        self.start_gather();
        let mut shown_rx = self.ctx.shown();
        self.shown = shown_rx.borrow().contains("calendar");
        self.tick_at = self.next_tick();
        loop {
            tokio::select! {
                Some(gathered) = self.gathered_rx.recv() => self.show(gathered),
                changed = self.inotify.events() => {
                    let change = self.watches.change(&changed?);
                    self.apply(change);
                }
                () = sleep_until(self.settle_at) => {
                    self.settle_at = None;
                    self.start_gather();
                }
                () = sleep_until(self.tick_at) => {
                    self.tick_at = self.next_tick();
                    self.refresh_if_due();
                    self.publish();
                }
                () = tokio::time::sleep_until(self.midnight_at) => self.start_day(),
                _ = self.region.changed_topics() => self.follow_region(),
                () = tokio::time::sleep_until(self.retry_watches_at), if self.watches.any_missing() => {
                    self.retry_watches_at = Instant::now() + RETRY_WATCHES_EVERY;
                    if let Some(Change::Calendars) = self.watches.add_missing(&self.inotify) {
                        self.start_gather();
                    }
                }
                changed = shown_rx.changed() => {
                    changed?;
                    let shown = shown_rx.borrow().contains("calendar");
                    if shown != self.shown {
                        self.shown = shown;
                        self.tick_at = self.shown.then(Instant::now);
                    }
                }
                cmd = self.ctx.cmd() => self.command(cmd),
            }
        }
    }

    fn apply(&mut self, change: Option<Change>) {
        match change {
            Some(Change::Calendars) => self.settle_at = Some(Instant::now() + SETTLE),
            Some(Change::Timers) => self.publish(),
            None => {}
        }
    }

    fn command(&mut self, cmd: Cmd) {
        let topic = cmd
            .args
            .get("topic")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        match cmd.verb.as_str() {
            "topic.open" => {
                self.view.open.insert(topic);
                self.publish();
            }
            "topic.close" => {
                self.view.open.remove(&topic);
            }
            "calendar.add" | "calendar.remove" | "calendar.join" => match self.ctx.acting() {
                Ok(()) => self.act(cmd),
                Err(refused) => cmd.reply.err(refused),
            },
            "calendar.refresh" => match self.ctx.acting() {
                Ok(()) => {
                    self.refreshed_at = Some(Instant::now());
                    refreshing(cmd);
                }
                Err(refused) => cmd.reply.err(refused),
            },
            other => {
                let unknown = format!("no command {other}");
                cmd.reply.err(CmdError::unknown(unknown));
            }
        }
    }

    fn act(&self, cmd: Cmd) {
        let text = |key: &str| {
            cmd.args
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
        };
        match cmd.verb.as_str() {
            "calendar.add" => match calendars::link(text("url")) {
                Some(url) => adding(url, cmd),
                None => cmd
                    .reply
                    .err(CmdError::bad_request("url: a calendar link".into())),
            },
            "calendar.remove" => removing(text("id").to_string(), cmd),
            "calendar.join" => match self.view.meeting_link(text("id")) {
                Ok(link) => match args::activation_token(&cmd.args) {
                    Ok(token) => joining(self.ctx.hub.clone(), link.to_string(), token, cmd),
                    Err(error) => cmd.reply.err(error),
                },
                Err(error) => cmd.reply.err(error),
            },
            other => {
                let unknown = format!("no command {other}");
                cmd.reply.err(CmdError::unknown(unknown));
            }
        }
    }
}
