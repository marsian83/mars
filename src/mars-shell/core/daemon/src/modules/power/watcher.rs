use std::collections::BTreeSet;
use std::future;
use std::mem;
use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use serde_json::json;
use tokio::time::Instant;

use super::PANEL;
use super::awake::Awake;
use super::daemon::{Background, BoostEvent, Effects};
use super::events::{BAR_READ_EVERY, open_uevents, power_event, profile_changed, sleep_logged};
use super::holds::{Holds, KeptHolds};
use super::info::{Eta, ReadTime};
use super::profile;
use super::reading::{ModeContext, Want, read_all};
use super::render::{PanelMemory, render};
use super::sys::{self, Sys};
use super::view;
use super::watch::{PerformanceFlag, Woke};
use crate::hub::Hub;
use crate::module::Ctx;
use crate::modules::idle;
use crate::util::beat::Beat;
use crate::util::behind::is_behind;
use crate::util::charge::Levels;
use crate::util::state_file_watch::StateFileWatch;
use crate::util::{mono, now_s, now_whole_s, sleep_until};

mod commands;
mod holding;

use holding::next_holds_wake;

const REREAD_AFTER_PLUG: Duration = Duration::from_secs(5);
const PANEL_READ_EVERY: Duration = Duration::from_secs(2);
const PANEL_FIRST_WATTS_AFTER: Duration = Duration::from_millis(700);
const GAME_MODE_TOPIC: &str = "gamemode";
const LID_TOPIC: &str = "arrangement.lid";
const MUSIC_TOPIC: &str = "media.now";
const SESSION_TOPIC: &str = "session";
const FOLLOWED: [&str; 4] = [GAME_MODE_TOPIC, LID_TOPIC, MUSIC_TOPIC, SESSION_TOPIC];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Reader {
    Bar,
    Panel,
}

pub(super) struct Watcher {
    ctx: Ctx,
    sys: Arc<Sys>,
    eta: Eta,
    tz: TimeZone,
    shown: bool,
    mem: PanelMemory,
    last_mode_context: ModeContext,
    details: Option<bool>,
    awake: Awake,
    levels: Levels,
    holds: Holds,
    kept: KeptHolds,
    beat: Beat,
}

impl Watcher {
    pub(super) fn new(ctx: Ctx, kept: KeptHolds, beat: Beat) -> Watcher {
        let sys = Arc::new(Sys::from_env(ctx.opts.dir.clone()));
        Watcher {
            ctx,
            sys,
            eta: Eta::default(),
            tz: TimeZone::try_system().unwrap_or(TimeZone::UTC),
            shown: false,
            mem: PanelMemory::default(),
            last_mode_context: ModeContext::default(),
            details: None,
            awake: Awake::off(),
            levels: Levels::default(),
            holds: kept.taken(),
            kept,
            beat,
        }
    }

    pub(super) async fn run(mut self) -> anyhow::Result<()> {
        let uevents = open_uevents();
        let mut profile = self.mode_watch();
        let mut shown_rx = self.ctx.shown();
        self.shown = shown_rx.borrow().contains(PANEL);
        let mut chosen_levels = self.follow_chosen_levels().await;
        self.first_read().await;
        self.restore_awake().await;
        let mut followed = self.ctx.hub.follow(&FOLLOWED);
        let mut background = self.background_in_front().await?;
        let mut sleep_log = self.sleep_log_watch();
        let mut next = Some(Instant::now() + BAR_READ_EVERY);
        let mut panel_at = self.shown.then(|| Instant::now() + PANEL_FIRST_WATTS_AFTER);
        loop {
            tokio::select! {
                biased;
                changed = shown_rx.changed() => {
                    changed?;
                    let shown = shown_rx.borrow().contains(PANEL);
                    if shown != self.shown {
                        panel_at = self.panel_shown(shown).await;
                    }
                }
                r = power_event(uevents.as_ref()) => {
                    r?;
                    let woke = Woke { power_supply_event: true, ..Woke::default() };
                    turned(&mut background, woke).await?;
                    self.read_now_and_then().await;
                    next = Some(Instant::now() + REREAD_AFTER_PLUG);
                }
                () = sleep_until(background.as_ref().map(Background::due)) => {
                    turned(&mut background, Woke::default()).await?;
                }
                event = next_boost(&mut background) => boosted(&mut background, event).await,
                () = sleep_until(next) => {
                    self.read_now_and_then().await;
                    next = Some(Instant::now() + BAR_READ_EVERY);
                }
                () = sleep_until(panel_at) => {
                    self.read(Reader::Panel).await;
                    panel_at = self.shown.then(|| Instant::now() + PANEL_READ_EVERY);
                }
                r = profile_changed(profile.as_mut()) => {
                    r?;
                    let woke = Woke { profile_notified: true, ..Woke::default() };
                    turned(&mut background, woke).await?;
                    self.publish_mode().await;
                }
                () = sleep_logged(&mut sleep_log) => {
                    let woke = Woke { sleep_logged: true, ..Woke::default() };
                    turned(&mut background, woke).await?;
                }
                () = sleep_until(self.awake.next_check(now_whole_s())) => self.end_awake_if_due().await,
                wake = next_holds_wake(&mut self.holds) => self.holds_woke(wake).await,
                changed = followed.changed_topics() => self.followed(&mut background, &changed).await?,
                Some(levels) = chosen_levels.changed() => self.follow_levels(&mut background, levels).await,
                cmd = self.ctx.cmd() => self.command(cmd).await,
            }
        }
    }

    async fn read_now_and_then(&mut self) {
        self.read(Reader::Bar).await;
        self.beat.awake_anyway();
    }

    async fn follow_chosen_levels(&mut self) -> idle::ChosenLevel<Levels> {
        let chosen = idle::ChosenLevel::follow(&self.ctx, |levels| levels).await;
        self.levels = chosen.now();
        chosen
    }

    fn mode_watch(&self) -> Option<profile::ProfileWatch> {
        self.sys
            .mode_watch()
            .map_err(|e| log::info!("power mode: {e}"))
            .ok()
            .flatten()
    }

    fn sleep_log_watch(&self) -> Option<StateFileWatch> {
        StateFileWatch::new(self.sys.path(sys::SLEEP_LOG_FOLDER), sys::SLEEP_LOG_FILE)
            .map_err(|e| log::warn!("power: the sleep log's watch: {e}"))
            .ok()
    }

    async fn background_in_front(&self) -> anyhow::Result<Option<Background>> {
        if is_behind(&self.ctx.hub) {
            return Ok(None);
        }
        self.start_background().await.map(Some)
    }

    async fn start_background(&self) -> anyhow::Result<Background> {
        let effects = self
            .ctx
            .acting()
            .map_or(Effects::LogOnly, |()| Effects::Act(self.ctx.hub.clone()));
        let performance = performance_flag(&self.ctx.hub);
        Background::start(
            Arc::clone(&self.sys),
            effects,
            performance,
            self.levels,
            self.ctx.shown(),
        )
        .await
    }

    async fn follow_levels(&mut self, background: &mut Option<Background>, levels: Levels) {
        self.levels = levels;
        if let Some(background) = background {
            background.follow_levels(levels);
        }
        self.read(Reader::Bar).await;
    }

    async fn followed(
        &mut self,
        background: &mut Option<Background>,
        changed: &BTreeSet<String>,
    ) -> anyhow::Result<()> {
        if changed.contains(LID_TOPIC) {
            self.lid_followed();
        }
        if changed.contains(MUSIC_TOPIC) {
            self.music_followed();
        }
        if changed.contains(SESSION_TOPIC) && background.is_some() == is_behind(&self.ctx.hub) {
            *background = self.background_in_front().await?;
        }
        if changed.contains(GAME_MODE_TOPIC)
            && let Some(background) = background
        {
            let flag = performance_flag(&self.ctx.hub);
            background.follow_performance_flag(flag).await?;
        }
        Ok(())
    }

    fn lid_followed(&mut self) {
        let opened = (self.ctx.hub.get(LID_TOPIC)).is_some_and(|lid| lid["shut"] == false);
        if opened {
            self.holds.sleep.lid_opened();
            self.publish_inhibitors();
        }
    }

    async fn first_read(&mut self) {
        self.ctx.state("power.cpu", json!({"text": ""}));
        self.ctx.state("power.details", json!({"open": false}));
        self.lid_followed();
        self.music_followed();
        self.publish_inhibitors();
        let reader = if self.shown {
            Reader::Panel
        } else {
            Reader::Bar
        };
        self.read(reader).await;
    }

    async fn panel_shown(&mut self, shown: bool) -> Option<Instant> {
        self.shown = shown;
        if !shown {
            self.mem.history.clear();
            self.mem.history_at = None;
            return None;
        }
        self.mem.cpu_last = None;
        self.read(Reader::Panel).await;
        Some(Instant::now() + PANEL_FIRST_WATTS_AFTER)
    }

    async fn read(&mut self, reader: Reader) {
        let want = Want {
            panel: reader == Reader::Panel && self.shown,
            history: self.mem.history_due(mono()),
            details: self.details,
        };
        let (sys, mut eta, tz) = (
            Arc::clone(&self.sys),
            mem::take(&mut self.eta),
            self.tz.clone(),
        );
        let Ok((reading, at, eta)) = tokio::task::spawn_blocking(move || {
            let at = ReadTime {
                mono: mono(),
                wall: now_s(),
            };
            (read_all(&sys, &mut eta, want, &tz, at), at, eta)
        })
        .await
        else {
            return;
        };
        self.eta = eta;
        self.last_mode_context.clone_from(&reading.context);
        let out = render(reading, &mut self.mem, &self.tz, at, self.levels);
        for (topic, value) in out.states {
            self.ctx.state(topic, value);
        }
        self.ctx.list("power.firmware", out.firmware);
        if out.details_closed {
            self.ctx
                .hub
                .merge_state("power.details", &json!({"open": false}));
        }
    }

    async fn publish_mode(&self) {
        let sys = Arc::clone(&self.sys);
        let Ok(current) = tokio::task::spawn_blocking(move || sys.profile()).await else {
            return;
        };
        let context = &self.last_mode_context;
        self.ctx.state(
            "power.mode",
            view::mode(
                &context.choices,
                &current,
                context.ac,
                &context.state,
                context.writable,
            ),
        );
    }

    async fn restore_awake(&mut self) {
        if self.ctx.acting().is_ok() {
            self.awake = Awake::restore(&self.ctx.hub, now_whole_s()).await;
        }
        self.ctx.state("power.awake", self.awake.topic());
    }

    async fn end_awake_if_due(&mut self) {
        if self.awake.end_if_due(now_whole_s()).await {
            self.ctx.state("power.awake", self.awake.topic());
        }
    }
}

async fn turned(background: &mut Option<Background>, woke: Woke) -> anyhow::Result<()> {
    match background {
        Some(background) => background.turn(woke).await,
        None => Ok(()),
    }
}

async fn boosted(background: &mut Option<Background>, event: BoostEvent) {
    if let Some(background) = background {
        background.boosted(event).await;
    }
}

async fn next_boost(background: &mut Option<Background>) -> BoostEvent {
    match background {
        Some(background) => background.boost_event().await,
        None => future::pending().await,
    }
}

fn performance_flag(hub: &Hub) -> PerformanceFlag {
    let up = hub
        .get(GAME_MODE_TOPIC)
        .and_then(|game_mode| game_mode.get("performance")?.as_bool())
        .unwrap_or(false);
    if up {
        PerformanceFlag::Up
    } else {
        PerformanceFlag::Down
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.kept.put_back(&mut self.holds);
    }
}
