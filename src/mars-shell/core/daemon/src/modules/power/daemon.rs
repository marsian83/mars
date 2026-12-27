use std::fs;
use std::future;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use rustix::time::ClockId;
use serde_json::{Map, Value, json};
use tokio::sync::watch;
use tokio::time::Instant;

use super::boost::{self, Boost};
use super::info::{self, Eta, HISTORY_SPAN, Info, ReadTime};
use super::sys::{self, Charger, Sys};
use super::view;
use super::watch::{Daemon, Lights, Notice, PerformanceFlag, Woke, World, WriteError};
use crate::hub::{Follower, Hub, Shown};
use crate::modules::display;
use crate::util::charge::Levels;
use crate::util::wayland::input_use::{Heeding, InputUse, InputUseWatch};
use crate::util::{mono, now_s, sleep_until};

const HISTORY: &str = "power-history.jsonl";
const HEALTH: &str = "power-health.jsonl";
const TOUCHPAD_TOPIC: &str = "hypr.touchpad";
const URGENCY_NORMAL: i64 = 1;
const URGENCY_CRITICAL: i64 = 2;
const LONGEST_WAIT: Duration = Duration::from_hours(1);
const NANOSECONDS_PER_SECOND: f64 = 1e9;

#[derive(Clone)]
pub(super) enum Effects {
    Act(Hub),
    LogOnly,
}

pub(super) struct Machine {
    sys: Arc<Sys>,
    eta: Eta,
    tz: TimeZone,
    effects: Effects,
    shown: watch::Receiver<Shown>,
}

fn boot_seconds() -> f64 {
    let t = rustix::time::clock_gettime(ClockId::Boottime);
    t.tv_sec as f64 + t.tv_nsec as f64 / NANOSECONDS_PER_SECOND
}

impl Machine {
    fn acting(&self) -> Option<&Hub> {
        match &self.effects {
            Effects::Act(hub) => Some(hub),
            Effects::LogOnly => None,
        }
    }

    fn append(&self, name: &str, entry: &Value) {
        if self.acting().is_none() {
            return log::info!("power (observing): would add to {name}: {entry}");
        }
        let appended = fs::create_dir_all(&self.sys.state_dir).and_then(|()| {
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.sys.state_file(name))?;
            writeln!(file, "{entry}")
        });
        if let Err(e) = appended {
            log::warn!("power: {name}: {e}");
        }
    }

    fn rewrite_history(&self, keep: &[Value]) -> std::io::Result<()> {
        let mut text = String::new();
        for sample in keep {
            text.push_str(&sample.to_string());
            text.push('\n');
        }
        sys::replace_file(&self.sys.state_file(HISTORY), &text)
    }
}

impl World for Machine {
    fn mono(&self) -> f64 {
        mono()
    }
    fn boot(&self) -> f64 {
        boot_seconds()
    }
    fn wall(&self) -> f64 {
        now_s()
    }
    fn today(&self) -> String {
        view::today(now_s(), &self.tz).to_string()
    }
    fn on_ac(&mut self) -> bool {
        self.sys.on_ac()
    }
    fn battery_info(&mut self) -> Option<Info> {
        let at = ReadTime {
            mono: mono(),
            wall: now_s(),
        };
        info::battery_info(&self.sys, &mut self.eta, at)
    }
    fn load_state(&mut self) -> Map<String, Value> {
        self.sys.load_state()
    }
    fn health_last_day(&mut self) -> Option<Value> {
        self.sys
            .load_jsonl(HEALTH)
            .last()
            .and_then(|e| e.get("d"))
            .cloned()
    }
    fn limit_path(&mut self) -> Option<PathBuf> {
        self.sys.limit_path()
    }
    fn limit_in_effect(&mut self) -> Option<i64> {
        self.sys.limit_in_effect()
    }
    fn profile(&mut self) -> String {
        self.sys.profile()
    }
    fn profile_choices(&mut self) -> Vec<String> {
        self.sys.profile_choices()
    }
    fn charger(&mut self) -> Option<Charger> {
        self.sys.charger()
    }
    fn deep_sleep_seconds(&mut self) -> Option<f64> {
        self.sys.deep_sleep_seconds()
    }
    fn sleep_kernel_log(&mut self) -> Option<String> {
        self.sys.sleep_kernel_log()
    }
    fn process_name(&mut self, process: u32) -> Option<String> {
        self.sys.process_name(process)
    }
    fn panel_open(&mut self) -> bool {
        self.shown.borrow().contains(super::PANEL)
    }
    fn write_limit(&mut self, level: i64) -> Result<(), WriteError> {
        if self.acting().is_none() {
            log::info!("power (observing): would set the charge limit to {level}");
            return Ok(());
        }
        self.sys
            .write_limit(level)
            .map_err(|failure| WriteError::from_failure(&failure))
    }
    fn write_profile(&mut self, profile: &str) -> Result<(), WriteError> {
        if self.acting().is_none() {
            log::info!("power (observing): would set the mode {profile}");
            return Ok(());
        }
        self.sys
            .write_mode(profile)
            .map_err(|failure| WriteError::from_failure(&failure))
    }
    fn save_state(&mut self, changes: Map<String, Value>) {
        if self.acting().is_none() {
            return log::info!("power (observing): would save {}", Value::Object(changes));
        }
        let changes = changes
            .iter()
            .map(|(key, value)| (key.as_str(), value.clone()))
            .collect();
        if let Err(e) = self.sys.save_state(changes) {
            log::warn!("power: power.json: {e}");
        }
    }
    fn append_history(&mut self, entry: Value) {
        self.append(HISTORY, &entry);
    }
    fn append_health(&mut self, entry: Value) {
        self.append(HEALTH, &entry);
    }
    fn trim_history(&mut self) {
        if self.acting().is_none() {
            return;
        }
        let keep = self.sys.load_history(HISTORY_SPAN * 2, now_s());
        if let Err(e) = self.rewrite_history(&keep) {
            log::warn!("power: {HISTORY}: {e}");
        }
    }
    fn notify(&mut self, notice: &Notice) {
        let urgency = if notice.urgency == "critical" {
            URGENCY_CRITICAL
        } else {
            URGENCY_NORMAL
        };
        let post = json!({"app": "Power", "summary": notice.title, "body": notice.body,
                          "icon": notice.icon, "urgency": urgency, "key": notice.tag,
                          "suppress_sound": notice.sound_instead.is_some(),
                          "shows_in_quiet": notice.is_low_battery_warning()});
        match self.acting() {
            Some(hub) => drop(hub.tell("notify", "notify.post", post)),
            None => log::info!("power (observing): would notify {post}"),
        }
        if let Some(event) = notice.sound_instead {
            self.sound(event);
        }
    }
    fn withdraw(&mut self, tag: &str) {
        match self.acting() {
            Some(hub) => drop(hub.tell("notify", "notify.withdraw", json!({"key": tag}))),
            None => log::info!("power (observing): would withdraw {tag}"),
        }
    }
    fn sound(&mut self, event: &str) {
        match self.acting() {
            Some(hub) => drop(hub.tell("sounds", "sounds.play", json!({"event": event}))),
            None => log::info!("power (observing): would play {event}"),
        }
    }
    fn osd(&mut self, profile: &str) {
        let Some(mode) = info::mode(profile) else {
            return;
        };
        let popup = json!({"icon": mode.osd_icon, "text": mode.label});
        match self.acting() {
            Some(hub) => drop(hub.tell("osd", "osd.show", popup)),
            None => log::info!("power (observing): would show {popup}"),
        }
    }
    fn run(&mut self, argv: &[&str]) -> String {
        let Some((program, args)) = argv.split_first() else {
            return String::new();
        };
        if self.acting().is_none() {
            log::info!("power (observing): would run {}", argv.join(" "));
            return String::new();
        }
        Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
            .unwrap_or_default()
    }
    fn log(&mut self, msg: &str) {
        log::info!("power: {msg}");
    }
    fn lights(&mut self) -> Lights {
        let name = |light: Option<PathBuf>| light.map(|light| display::name_of(&light));
        Lights {
            screen: name(display::panel_backlight(&self.sys.root)),
            keyboard: name(display::keyboard_light(&self.sys.root)),
        }
    }
}

pub(super) enum BoostEvent {
    Input(InputUse),
    Touched,
    TouchRanOut,
}

pub(super) struct Background {
    running: Option<(Daemon, Machine)>,
    boost: Boost,
    input: Option<InputUseWatch>,
    touches: Option<Follower>,
}

async fn next_input_use(input: Option<&mut InputUseWatch>) -> InputUse {
    match input {
        Some(input) => input.changed().await,
        None => future::pending().await,
    }
}

async fn next_touch(touches: Option<&mut Follower>) {
    match touches {
        Some(touches) => drop(touches.changed_topics().await),
        None => future::pending().await,
    }
}

impl Background {
    pub(super) async fn start(
        sys: Arc<Sys>,
        effects: Effects,
        performance: PerformanceFlag,
        levels: Levels,
        shown: watch::Receiver<Shown>,
    ) -> anyhow::Result<Background> {
        let boost = Boost::new(Arc::clone(&sys), &effects);
        let (input, touches) = match &effects {
            Effects::Act(hub) => (
                Some(InputUseWatch::start(boost::HOLD, Heeding::InputAlone)),
                Some(hub.follow(&[TOUCHPAD_TOPIC])),
            ),
            Effects::LogOnly => (None, None),
        };
        let mut machine = Machine {
            sys,
            eta: Eta::default(),
            tz: TimeZone::try_system().unwrap_or(TimeZone::UTC),
            effects,
            shown,
        };
        let running = tokio::task::spawn_blocking(move || {
            let mut daemon = Daemon::new(&mut machine, performance, levels);
            daemon.start(&mut machine);
            (daemon, machine)
        })
        .await?;
        let mut background = Background {
            running: Some(running),
            boost,
            input,
            touches,
        };
        background.follow_profile().await;
        Ok(background)
    }

    fn daemon(&self) -> &Daemon {
        &self
            .running
            .as_ref()
            .expect("the daemon is only out on the pool inside turn()")
            .0
    }

    pub(super) fn due(&self) -> Instant {
        let left = self.daemon().due - mono();
        Instant::now() + Duration::from_secs_f64(left.clamp(0.0, LONGEST_WAIT.as_secs_f64()))
    }

    async fn follow_profile(&mut self) {
        let daemon = self.daemon();
        let (profile, powered_by) = (daemon.last_profile.clone(), daemon.powered_by());
        self.boost.follow(&profile, powered_by).await;
    }

    pub(super) async fn turn(&mut self, woke: Woke) -> anyhow::Result<()> {
        self.on_pool(move |daemon, machine| {
            daemon.turn(machine, woke);
        })
        .await?;
        self.follow_profile().await;
        Ok(())
    }

    pub(super) async fn follow_performance_flag(
        &mut self,
        flag: PerformanceFlag,
    ) -> anyhow::Result<()> {
        self.on_pool(move |daemon, machine| {
            daemon.follow_performance_flag(machine, flag);
        })
        .await
    }

    pub(super) fn follow_levels(&mut self, levels: Levels) {
        self.running
            .as_mut()
            .expect("the daemon is only out on the pool inside turn()")
            .0
            .follow_levels(levels);
    }

    async fn on_pool<F>(&mut self, act: F) -> anyhow::Result<()>
    where
        F: FnOnce(&mut Daemon, &mut Machine) + Send + 'static,
    {
        let (mut daemon, mut machine) = self
            .running
            .take()
            .expect("the daemon's work is awaited one piece at a time");
        let running = tokio::task::spawn_blocking(move || {
            act(&mut daemon, &mut machine);
            (daemon, machine)
        })
        .await?;
        self.running = Some(running);
        Ok(())
    }

    pub(super) async fn boost_event(&mut self) -> BoostEvent {
        tokio::select! {
            input = next_input_use(self.input.as_mut()) => BoostEvent::Input(input),
            () = next_touch(self.touches.as_mut()) => BoostEvent::Touched,
            () = sleep_until(self.boost.touched_until()) => BoostEvent::TouchRanOut,
        }
    }

    pub(super) async fn boosted(&mut self, event: BoostEvent) {
        match event {
            BoostEvent::Input(input) => self.boost.input_changed(input).await,
            BoostEvent::Touched => self.boost.touched().await,
            BoostEvent::TouchRanOut => self.boost.touch_ran_out().await,
        }
        if let Some((daemon, machine)) = self.running.as_mut() {
            daemon.woke(&*machine);
        }
    }
}
