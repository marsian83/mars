use std::fmt::Write as _;
use std::io::Error as IoError;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Map, Value, json};
use thiserror::Error;

use super::info::{self, Info, PoweredBy, SAMPLE_EVERY, sleep_drained, sleep_rate};
use super::sleep_culprit::{self, Device, SleepCulprit};
use super::sys::Charger;
use crate::util::age;
use crate::util::charge::{self, Levels};
use crate::util::py;
use crate::util::root_socket::RootFailure;

#[derive(Debug, Error)]
#[error("{reason}")]
pub(super) struct WriteError {
    reason: String,
}

impl WriteError {
    pub(super) fn from_io(error: &IoError) -> WriteError {
        let message = error.to_string();
        let reason = message
            .split(" (os error")
            .next()
            .unwrap_or(&message)
            .to_string();
        WriteError { reason }
    }

    pub(super) fn from_failure(failure: &RootFailure) -> WriteError {
        match failure {
            RootFailure::Io(error) => WriteError::from_io(error),
            RootFailure::Refused(_) | RootFailure::Unanswered => WriteError {
                reason: failure.to_string(),
            },
        }
    }
}

const TICK_EVERY: Duration = Duration::from_secs(30);
const SLEEP_REPORT_MIN: Duration = Duration::from_mins(15);
const SLEEP_REPORT_AFTER: Duration = Duration::from_secs(10);
const RESUMED_AFTER_GAP: Duration = Duration::from_secs(1);
const CHARGER_CHECK_AFTER: Duration = Duration::from_secs(5);
const KEEPUP_WARN_AFTER: Duration = Duration::from_mins(1);
const DUE_MARGIN: Duration = Duration::from_millis(100);
const SAVER_SCREEN_PERCENT: i64 = 40;
const LOW_WARNED: &str = "low_warned";
const BRIGHTNESSCTL_PERCENT_FIELD: usize = 3;
const GAME_PROFILE: &str = "performance";
const TAG: &str = "mars-power";
const SLEEP_TAG: &str = "mars-power-sleep";
const SLEEP_CULPRIT_TAG: &str = "mars-power-sleep-culprit";
const SLEEP_ICON: &str = "weather-clear-night-symbolic";
const LOW_BATTERY_SOUND: &str = "battery-low";
const PLUGGED_SOUND: &str = "power-plug";
const UNPLUGGED_SOUND: &str = "power-unplug";

pub(super) struct Notice<'text> {
    pub title: &'text str,
    pub body: &'text str,
    pub icon: &'text str,
    pub urgency: &'text str,
    pub tag: &'text str,
    pub sound_instead: Option<&'text str>,
}

impl Notice<'_> {
    #[must_use]
    pub(super) fn is_low_battery_warning(&self) -> bool {
        self.sound_instead == Some(LOW_BATTERY_SOUND)
    }
}

pub(super) trait World {
    fn mono(&self) -> f64;
    fn boot(&self) -> f64;
    fn wall(&self) -> f64;
    fn today(&self) -> String;
    fn on_ac(&mut self) -> bool;
    fn battery_info(&mut self) -> Option<Info>;
    fn load_state(&mut self) -> Map<String, Value>;
    fn health_last_day(&mut self) -> Option<Value>;
    fn limit_path(&mut self) -> Option<PathBuf>;
    fn limit_in_effect(&mut self) -> Option<i64>;
    fn profile(&mut self) -> String;
    fn profile_choices(&mut self) -> Vec<String>;
    fn charger(&mut self) -> Option<Charger>;
    fn deep_sleep_seconds(&mut self) -> Option<f64>;
    fn sleep_kernel_log(&mut self) -> Option<String>;
    fn process_name(&mut self, process: u32) -> Option<String>;
    fn panel_open(&mut self) -> bool;
    fn write_limit(&mut self, level: i64) -> Result<(), WriteError>;
    fn write_profile(&mut self, profile: &str) -> Result<(), WriteError>;
    fn save_state(&mut self, changes: Map<String, Value>);
    fn append_history(&mut self, entry: Value);
    fn append_health(&mut self, entry: Value);
    fn trim_history(&mut self);
    fn notify(&mut self, notice: &Notice);
    fn withdraw(&mut self, tag: &str);
    fn osd(&mut self, profile: &str);
    fn sound(&mut self, event: &str);
    fn run(&mut self, argv: &[&str]) -> String;
    fn log(&mut self, msg: &str);
    fn lights(&mut self) -> Lights;
}

pub(super) struct Lights {
    pub screen: Option<String>,
    pub keyboard: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Osd {
    Show,
    Hide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LimitCheck {
    Start,
    AfterSleep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sample {
    IfDue,
    Now,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Woke {
    pub power_supply_event: bool,
    pub profile_notified: bool,
    pub sleep_logged: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PerformanceFlag {
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GameHold {
    Off,
    Holding,
    GivenWay,
}

impl GameHold {
    fn after(self, flag: PerformanceFlag) -> GameHold {
        match (flag, self) {
            (PerformanceFlag::Down, _) => GameHold::Off,
            (PerformanceFlag::Up, GameHold::Off) => GameHold::Holding,
            (PerformanceFlag::Up, held) => held,
        }
    }
}

#[derive(Clone, Debug)]
struct ForcedMode {
    pub profile: String,
    pub osd: Osd,
}

struct ProfileRead {
    profile: String,
    own_write: Option<Osd>,
}

#[derive(Clone, Copy, Debug)]
struct Clocks {
    mono: f64,
    boot: f64,
}

#[derive(Clone, Debug)]
struct BeforeSleep {
    battery: Info,
    ac: bool,
    deep_seconds: Option<f64>,
}

#[derive(Clone, Debug)]
struct PendingSleep {
    battery: Info,
    slept: f64,
    resumed_at: f64,
    deep_seconds: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each warning is armed and spent on its own"
)]
struct Warned {
    pub low: bool,
    pub saver: bool,
    pub critical: bool,
    pub low_kept: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct PluggedIn {
    pub at: f64,
    pub charger_checked: bool,
    pub drain_since: Option<f64>,
    pub keepup_warned: bool,
}

pub(super) struct Daemon {
    ac: bool,
    forced: Option<ForcedMode>,
    game: GameHold,
    clocks: Clocks,
    before_sleep: Option<BeforeSleep>,
    pending_sleep: Option<PendingSleep>,
    slow_to_wake_told: Vec<Device>,
    resumed: bool,
    last_sample: Option<f64>,
    health_day: Option<Value>,
    warned: Warned,
    levels: Levels,
    pub(super) due: f64,
    plugged: PluggedIn,
    pub(super) last_profile: String,
}

fn one(key: &str, value: Value) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(key.into(), value);
    map
}

fn round_to(x: f64, digits: usize) -> f64 {
    format!("{x:.digits$}").parse().unwrap_or(x)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "floored first, and any wall clock in seconds fits an i64"
)]
fn whole_seconds(t: f64) -> i64 {
    t.floor() as i64
}

fn notice<'text>(title: &'text str, body: &'text str, icon: &'text str) -> Notice<'text> {
    Notice {
        title,
        body,
        icon,
        urgency: "normal",
        tag: TAG,
        sound_instead: None,
    }
}

fn keep_limit(w: &mut dyn World, check: LimitCheck) {
    let (state, path) = (w.load_state(), w.limit_path());
    if path.is_none() {
        return;
    }
    let Some(limit) = info::saved_whole_limit(&state) else {
        return;
    };
    let want = if state.get("full_once").is_some_and(py::truthy) {
        info::FULL
    } else {
        limit
    };
    if w.limit_in_effect() == Some(want) {
        return;
    }
    let Err(e) = w.write_limit(want) else {
        return;
    };
    w.log(&format!("restore charge limit: {e}"));
    if check == LimitCheck::AfterSleep {
        let body = format!(
            "The firmware isn't answering after the sleep ({e}) · SUPER+SHIFT+R runs setup, which re-probes it"
        );
        w.notify(&notice(
            "Charge limit not restored",
            &body,
            "battery-level-80-symbolic",
        ));
    }
}

fn restore_limit_after_full_once(w: &mut dyn World) {
    let (state, path) = (w.load_state(), w.limit_path());
    let (true, Some(_)) = (state.get("full_once").is_some_and(py::truthy), path) else {
        return;
    };
    let back = info::saved_whole_limit(&state).unwrap_or(info::FULL);
    if let Err(e) = w.write_limit(back) {
        w.log(&format!("restore charge limit: {e}"));
    }
    w.save_state(one("full_once", Value::Null));
}

fn sleep_report_title(lost: f64, hours: f64) -> String {
    if sleep_drained(lost, hours) {
        "Battery drained in sleep".to_string()
    } else {
        format!("Slept {}", age::duration(hours * 3600.0))
    }
}

fn report_sleep(w: &mut dyn World, sleep: &PendingSleep, after: &Info, deep_after: Option<f64>) {
    let before = &sleep.battery;
    if after.full == 0 || after.now > before.now {
        return;
    }
    let lost = (100 * (before.now - after.now)) as f64 / after.full as f64;
    let hours = sleep.slept / 3600.0;
    let mut last = Map::new();
    last.insert("t".into(), whole_seconds(w.wall()).into());
    last.insert("hours".into(), round_to(hours, 2).into());
    last.insert("lost".into(), round_to(lost, 1).into());
    let mut body = format!(
        "{}% → {}% over {}",
        before.capacity,
        after.capacity,
        age::duration(hours * 3600.0)
    );
    if let Some(rate) = sleep_rate(lost, hours) {
        write!(body, " · {rate:.1}%/h").expect("writing to a String can't fail");
    }
    let mut title = sleep_report_title(lost, hours);
    if let (Some(deep_before), Some(deep_after)) = (sleep.deep_seconds, deep_after) {
        let hibernated = deep_after < deep_before
            || w.sleep_kernel_log()
                .as_deref()
                .is_some_and(sleep_culprit::followed_hibernation);
        if hibernated {
            last.insert("hibernated".into(), true.into());
            body.push_str(" · hibernated");
        } else {
            let share = ((deep_after - deep_before) / sleep.slept).min(1.0);
            last.insert("deep".into(), round_to(share, 3).into());
            write!(body, " · {} deep sleep", py::pct0(share))
                .expect("writing to a String can't fail");
            if share < info::DEEP_ENOUGH {
                title = "Sleep wasn't deep".into();
            }
        }
    }
    w.save_state(one("last_sleep", Value::Object(last)));
    w.notify(&Notice {
        title: &title,
        body: &body,
        tag: SLEEP_TAG,
        ..notice(&title, &body, SLEEP_ICON)
    });
}

impl Daemon {
    pub(super) fn new(w: &mut dyn World, performance: PerformanceFlag, levels: Levels) -> Daemon {
        let ac = w.on_ac();
        let mono = w.mono();
        let health_day = w.health_last_day();
        let state = w.load_state();
        let saver = state.get("saver").is_some_and(py::truthy);
        let low_kept = state.get(LOW_WARNED).is_some_and(py::truthy);
        Daemon {
            ac,
            forced: None,
            game: GameHold::Off.after(performance),
            clocks: Clocks {
                mono,
                boot: w.boot(),
            },
            before_sleep: None,
            pending_sleep: None,
            slow_to_wake_told: Vec::new(),
            resumed: false,
            last_sample: None,
            health_day,
            warned: Warned {
                low: low_kept || (saver && levels.saver_below <= levels.warn_at),
                saver,
                critical: false,
                low_kept,
            },
            levels,
            due: mono,
            plugged: PluggedIn {
                at: mono,
                ..PluggedIn::default()
            },
            last_profile: String::new(),
        }
    }

    fn set_mode(&mut self, w: &mut dyn World, profile: &str, osd: Osd) {
        if !w.profile_choices().iter().any(|p| p == profile) || w.profile() == profile {
            return;
        }
        match w.write_profile(profile) {
            Ok(()) => {
                self.forced = Some(ForcedMode {
                    profile: profile.to_string(),
                    osd,
                });
            }
            Err(e) => w.log(&format!("set profile {profile}: {e}")),
        }
    }

    fn wanted_mode(&self, w: &mut dyn World) -> String {
        if !self.ac && self.game == GameHold::Holding {
            return GAME_PROFILE.into();
        }
        info::kept_mode(&w.load_state(), &w.profile_choices(), self.powered_by()).to_owned()
    }

    fn apply_wanted_mode(&mut self, w: &mut dyn World, osd: Osd) {
        let profile = self.wanted_mode(w);
        self.set_mode(w, &profile, osd);
    }

    pub(super) fn powered_by(&self) -> PoweredBy {
        PoweredBy::from_on_ac(self.ac)
    }

    pub(super) fn follow_performance_flag(&mut self, w: &mut dyn World, flag: PerformanceFlag) {
        let wanted_before = self.wanted_mode(w);
        self.game = self.game.after(flag);
        if self.wanted_mode(w) != wanted_before {
            self.apply_wanted_mode(w, Osd::Hide);
        }
    }

    pub(super) fn start(&mut self, w: &mut dyn World) {
        let state = w.load_state();
        if state.get("full_once").is_some_and(py::truthy) && !self.ac {
            w.save_state(one("full_once", Value::Null));
        }
        keep_limit(w, LimitCheck::Start);
        self.apply_wanted_mode(w, Osd::Hide);
        w.trim_history();
        self.last_profile = self.read_profile(w).profile;
    }

    fn read_profile(&mut self, w: &mut dyn World) -> ProfileRead {
        let profile = w.profile();
        let own_write = self
            .forced
            .take()
            .filter(|forced| forced.profile == profile)
            .map(|forced| forced.osd);
        ProfileRead { profile, own_write }
    }

    fn on_power_source(&mut self, w: &mut dyn World) {
        w.sound(if self.ac {
            PLUGGED_SOUND
        } else {
            UNPLUGGED_SOUND
        });
        if self.ac {
            self.plugged = PluggedIn {
                at: w.mono(),
                ..PluggedIn::default()
            };
            if self.warned.low || self.warned.saver || self.warned.critical {
                w.withdraw(TAG);
            }
            let mut cleared = one("saver", Value::Null);
            if self.warned.low_kept {
                cleared.insert(LOW_WARNED.into(), Value::Null);
            }
            self.warned = Warned::default();
            w.save_state(cleared);
        } else {
            restore_limit_after_full_once(w);
        }
        self.apply_wanted_mode(w, Osd::Show);
        self.sample(w, Sample::Now);
    }

    fn on_profile_change(&mut self, w: &mut dyn World, read: &ProfileRead) {
        let profile = read.profile.as_str();
        let on_battery = !w.on_ac();
        let power_source_followed = on_battery != self.ac;
        if read.own_write.is_none() && power_source_followed {
            w.save_state(one(self.powered_by().kept_mode_key(), profile.into()));
        }
        if on_battery && self.game == GameHold::Holding && profile != GAME_PROFILE {
            self.game = GameHold::GivenWay;
        }
        if read.own_write.unwrap_or(Osd::Show) == Osd::Show && !w.panel_open() {
            w.osd(profile);
        }
    }

    fn sample(&mut self, w: &mut dyn World, when: Sample) {
        let mono = w.mono();
        if when == Sample::IfDue && mono - self.last_sample_at() < SAMPLE_EVERY.as_secs_f64() {
            return;
        }
        let Some(info) = w.battery_info() else { return };
        self.last_sample = Some(mono);
        w.append_history(json!({
            "t": whole_seconds(w.wall()),
            "c": info.capacity,
            "ac": i64::from(self.ac),
            "chg": i64::from(info.charging),
        }));
        let today = w.today();
        if self.health_day.as_ref().and_then(Value::as_str) != Some(today.as_str())
            && info.full != 0
        {
            self.health_day = Some(today.clone().into());
            w.append_health(json!({"d": today, "full": info.full, "design": info.design, "cycles": info.cycles}));
            w.trim_history();
        }
    }

    fn last_sample_at(&self) -> f64 {
        self.last_sample.unwrap_or(-SAMPLE_EVERY.as_secs_f64())
    }

    fn dim_for_saver(w: &mut dyn World, screen: &str) {
        let level = w.run(&["brightnessctl", "-m", "-d", screen]);
        let percent = level
            .split(',')
            .nth(BRIGHTNESSCTL_PERCENT_FIELD)
            .map(|field| py::int(field.trim_end_matches('%')).unwrap_or(0));
        if percent.is_some_and(|percent| percent > SAVER_SCREEN_PERCENT) {
            let dimmed = format!("{SAVER_SCREEN_PERCENT}%");
            w.run(&["brightnessctl", "-q", "-d", screen, "set", &dimmed]);
        }
    }

    fn battery_saver(&mut self, w: &mut dyn World, info: &Info) {
        self.warned.saver = true;
        w.save_state(one("saver", true.into()));
        self.set_mode(w, "low-power", Osd::Hide);
        let lights = w.lights();
        if let Some(keyboard) = &lights.keyboard {
            w.run(&["brightnessctl", "-q", "-d", keyboard, "set", "0"]);
        }
        if let Some(screen) = &lights.screen {
            Self::dim_for_saver(w, screen);
        }
        let body = format!(
            "{}% left · Low power mode, screen and keyboard dimmed",
            info.capacity
        );
        w.notify(&Notice {
            sound_instead: Some(LOW_BATTERY_SOUND),
            ..notice("Battery saver on", &body, "battery-level-20-symbolic")
        });
    }

    pub(super) fn woke(&mut self, w: &dyn World) {
        let now = Clocks {
            mono: w.mono(),
            boot: w.boot(),
        };
        let slept = (now.boot - self.clocks.boot) - (now.mono - self.clocks.mono);
        self.clocks = now;
        if slept > RESUMED_AFTER_GAP.as_secs_f64() {
            self.due = now.mono;
            self.resumed = true;
        }
        if slept > SLEEP_REPORT_MIN.as_secs_f64()
            && let Some(before) = self.before_sleep.as_ref().filter(|b| !b.ac)
        {
            self.pending_sleep = Some(PendingSleep {
                battery: before.battery.clone(),
                slept,
                resumed_at: now.mono,
                deep_seconds: before.deep_seconds,
            });
        }
    }

    fn tell_sleep_culprit(&mut self, w: &mut dyn World) {
        let Some(kernel_log) = w.sleep_kernel_log() else {
            return;
        };
        let Some(culprit) = SleepCulprit::named_in(&kernel_log) else {
            self.slow_to_wake_told.clear();
            return;
        };
        if let Some(slow) = culprit.slow_device() {
            if self.slow_to_wake_told.contains(slow) {
                return;
            }
            self.slow_to_wake_told.push(slow.clone());
        }
        let culprit = culprit.with_processes_named(|process| w.process_name(process));
        w.notify(&Notice {
            tag: SLEEP_CULPRIT_TAG,
            ..notice(culprit.title(), &culprit.told(), SLEEP_ICON)
        });
    }

    fn schedule(&mut self, mono: f64) {
        let mut soon = vec![
            mono + TICK_EVERY.as_secs_f64(),
            self.last_sample_at() + SAMPLE_EVERY.as_secs_f64(),
        ];
        if let Some(sleep) = &self.pending_sleep {
            soon.push(sleep.resumed_at + SLEEP_REPORT_AFTER.as_secs_f64());
        }
        if self.ac && !self.plugged.charger_checked {
            soon.push(self.plugged.at + CHARGER_CHECK_AFTER.as_secs_f64());
        }
        if self.ac
            && !self.plugged.keepup_warned
            && let Some(since) = self.plugged.drain_since.filter(|s| *s != 0.0)
        {
            soon.push(since + KEEPUP_WARN_AFTER.as_secs_f64());
        }
        self.due = soon
            .into_iter()
            .filter(|t| *t > mono)
            .fold(f64::INFINITY, f64::min)
            + DUE_MARGIN.as_secs_f64();
    }

    fn tick(&mut self, w: &mut dyn World) {
        let mono = w.mono();
        self.check(w, mono);
        let after = w.mono();
        self.schedule(after);
    }

    fn check(&mut self, w: &mut dyn World, mono: f64) {
        if w.on_ac() != self.ac {
            self.ac = !self.ac;
            self.on_power_source(w);
        }
        let Some(info) = w.battery_info() else { return };
        if self.resumed {
            self.resumed = false;
            keep_limit(w, LimitCheck::AfterSleep);
        }
        self.follow_sleep(w, mono, &info);
        if !self.ac && info.status == "Discharging" {
            self.warn_low(w, &info);
        }
        if info.capacity > self.levels.rearm_above() {
            if self.warned.low_kept {
                w.save_state(one(LOW_WARNED, Value::Null));
            }
            self.warned = Warned::default();
        }
        if self.ac {
            self.check_charger(w, mono);
            self.check_keepup(w, mono, &info);
        }
        self.sample(w, Sample::IfDue);
    }

    fn follow_sleep(&mut self, w: &mut dyn World, mono: f64, info: &Info) {
        let Some(sleep) = self.pending_sleep.take() else {
            let deep_seconds = w.deep_sleep_seconds();
            self.before_sleep = Some(BeforeSleep {
                battery: info.clone(),
                ac: self.ac,
                deep_seconds,
            });
            return;
        };
        if mono - sleep.resumed_at < SLEEP_REPORT_AFTER.as_secs_f64() {
            self.pending_sleep = Some(sleep);
            return;
        }
        if !self.ac {
            let deep_after = w.deep_sleep_seconds();
            report_sleep(w, &sleep, info, deep_after);
        }
    }

    fn warn_low(&mut self, w: &mut dyn World, info: &Info) {
        let capacity = info.capacity;
        if charge::is_critical(capacity) && !self.warned.critical {
            self.warned.critical = true;
            let body = format!("{capacity}% left · plug in now");
            w.notify(&Notice {
                urgency: "critical",
                sound_instead: Some(LOW_BATTERY_SOUND),
                ..notice("Battery critical", &body, "battery-level-10-symbolic")
            });
        }
        let low = self.levels.is_low(capacity) && !self.warned.low;
        if self.levels.saves_power(capacity) && !self.warned.saver {
            self.battery_saver(w, info);
            self.warned.low |= low;
        } else if low {
            self.warned.low = true;
            self.warned.low_kept = true;
            w.save_state(one(LOW_WARNED, true.into()));
            let body = format!("{capacity}% left · plug in soon");
            w.notify(&Notice {
                sound_instead: Some(LOW_BATTERY_SOUND),
                ..notice("Battery low", &body, "battery-level-20-symbolic")
            });
        }
    }

    pub(super) fn follow_levels(&mut self, levels: Levels) {
        self.levels = levels;
    }

    fn check_charger(&mut self, w: &mut dyn World, mono: f64) {
        if self.plugged.charger_checked
            || mono - self.plugged.at <= CHARGER_CHECK_AFTER.as_secs_f64()
        {
            return;
        }
        self.plugged.charger_checked = true;
        if let Some(charger) = w.charger().filter(|c| !c.power_delivery) {
            let body = format!(
                "{} · not enough to run the laptop, it may still drain",
                charger.label
            );
            w.notify(&notice("Slow charger", &body, "ac-adapter-symbolic"));
        }
    }

    fn check_keepup(&mut self, w: &mut dyn World, mono: f64, info: &Info) {
        let draining_on_ac =
            info.status == "Discharging" && info.capacity as f64 <= info.limit.percent();
        if !draining_on_ac {
            self.plugged.drain_since = None;
            return;
        }
        let since = self
            .plugged
            .drain_since
            .filter(|s| *s != 0.0)
            .unwrap_or(mono);
        self.plugged.drain_since = Some(since);
        if mono - since > KEEPUP_WARN_AFTER.as_secs_f64() && !self.plugged.keepup_warned {
            self.plugged.keepup_warned = true;
            let body = format!(
                "Draining at {:.0} W while plugged in · try a stronger charger",
                info.watts
            );
            w.notify(&notice(
                "Charger can't keep up",
                &body,
                "ac-adapter-symbolic",
            ));
        }
    }

    pub(super) fn turn(&mut self, w: &mut dyn World, woke: Woke) {
        self.woke(w);
        if woke.sleep_logged {
            self.tell_sleep_culprit(w);
        }
        let ticked = woke.power_supply_event || w.mono() >= self.due;
        if ticked {
            self.tick(w);
        } else if !woke.profile_notified {
            return;
        }
        let read = self.read_profile(w);
        if read.profile != self.last_profile && info::mode(&read.profile).is_some() {
            self.last_profile.clone_from(&read.profile);
            self.on_profile_change(w, &read);
        }
    }

    #[cfg(test)]
    fn json(&self) -> Value {
        let last_sample = self.last_sample.map_or_else(
            || Value::from(whole_seconds(self.last_sample_at())),
            Value::from,
        );
        json!({
            "ac": self.ac,
            "forced": self.forced.as_ref().map(|f| json!([f.profile, f.osd == Osd::Show])),
            "due": self.due,
            "resumed": self.resumed,
            "last_sample": last_sample,
            "health_day": self.health_day,
            "saver_fired": self.warned.saver,
            "critical_fired": self.warned.critical,
            "plugged_at": self.plugged.at,
            "charger_checked": self.plugged.charger_checked,
            "drain_since": self.plugged.drain_since,
            "keepup_warned": self.plugged.keepup_warned,
            "pending": self.pending_sleep.as_ref().map(|p| json!([p.slept, p.resumed_at, p.deep_seconds])),
            "snapshot": self.before_sleep.is_some(),
        })
    }
}

#[cfg(test)]
mod goldens {
    use std::fs;
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use jiff::tz::TimeZone;

    use super::*;
    use crate::modules::power::goldens::type_the_recorded_batteries;
    use crate::modules::power::info::{Eta, HISTORY_SPAN, ReadTime};
    use crate::modules::power::sys::{self, Sys};
    use crate::modules::power::view;

    const GOLDENS: &str = include_str!("../../../../goldens/power_daemon.jsonl");
    const GOLDENS_ZONE: &str = "Europe/Berlin";

    #[derive(Clone, Copy, Debug)]
    struct Clock {
        mono: f64,
        boot: f64,
        wall: f64,
    }

    struct Fake {
        sys: Sys,
        eta: Eta,
        clock: Clock,
        effects: Vec<Value>,
        screen: String,
        panel_open: bool,
    }

    fn json_lines(entries: &[Value]) -> String {
        entries.iter().fold(String::new(), |mut out, entry| {
            writeln!(out, "{entry}").unwrap();
            out
        })
    }

    impl Fake {
        fn write(&mut self, path: &Path, value: &str) -> Result<(), WriteError> {
            self.effects
                .push(json!(["write", self.relative(path), value]));
            fs::write(path, value).map_err(|e| WriteError::from_io(&e))
        }

        fn relative(&self, p: &Path) -> String {
            p.strip_prefix(&self.sys.root)
                .unwrap_or(p)
                .to_string_lossy()
                .into_owned()
        }

        fn append(&mut self, name: &str, entry: &Value) {
            self.effects.push(json!(["append", name, entry]));
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.sys.state_file(name))
                .unwrap();
            writeln!(file, "{entry}").unwrap();
        }
    }

    impl World for Fake {
        fn mono(&self) -> f64 {
            self.clock.mono
        }
        fn boot(&self) -> f64 {
            self.clock.boot
        }
        fn wall(&self) -> f64 {
            self.clock.wall
        }
        fn today(&self) -> String {
            view::today(self.clock.wall, &TimeZone::get(GOLDENS_ZONE).unwrap()).to_string()
        }
        fn on_ac(&mut self) -> bool {
            self.sys.on_ac()
        }
        fn battery_info(&mut self) -> Option<Info> {
            let at = ReadTime {
                mono: self.clock.mono,
                wall: self.clock.wall,
            };
            info::battery_info(&self.sys, &mut self.eta, at)
        }
        fn load_state(&mut self) -> Map<String, Value> {
            self.sys.load_state()
        }
        fn health_last_day(&mut self) -> Option<Value> {
            self.sys
                .load_jsonl("power-health.jsonl")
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
            self.panel_open
        }
        fn write_limit(&mut self, level: i64) -> Result<(), WriteError> {
            let path = self.sys.limit_path().expect("a limit file in the tree");
            self.write(&path, &level.to_string())
        }
        fn write_profile(&mut self, profile: &str) -> Result<(), WriteError> {
            let path = self.sys.path(sys::PROFILE);
            self.write(&path, profile)
        }
        fn save_state(&mut self, changes: Map<String, Value>) {
            self.effects.push(json!(["save", changes]));
            let mut state = self.sys.load_state();
            state.extend(changes);
            state.retain(|_, v| !v.is_null());
            fs::write(
                self.sys.state_file("power.json"),
                Value::Object(state).to_string(),
            )
            .unwrap();
        }
        fn append_history(&mut self, entry: Value) {
            self.append("power-history.jsonl", &entry);
        }
        fn append_health(&mut self, entry: Value) {
            self.append("power-health.jsonl", &entry);
        }
        fn trim_history(&mut self) {
            self.effects.push(json!(["trim"]));
            let keep = self.sys.load_history(HISTORY_SPAN * 2, self.clock.wall);
            fs::write(
                self.sys.state_file("power-history.jsonl"),
                json_lines(&keep),
            )
            .unwrap();
        }
        fn notify(&mut self, notice: &Notice) {
            self.effects.push(json!([
                "notify",
                notice.title,
                notice.body,
                notice.icon,
                notice.urgency,
                notice.tag
            ]));
        }
        fn withdraw(&mut self, _tag: &str) {}
        fn osd(&mut self, profile: &str) {
            self.effects.push(json!(["osd", profile]));
        }
        fn sound(&mut self, _event: &str) {}
        fn run(&mut self, argv: &[&str]) -> String {
            self.effects.push(json!(["run", argv]));
            if argv.contains(&"-m") {
                self.screen.clone()
            } else {
                String::new()
            }
        }
        fn log(&mut self, _msg: &str) {}
        fn lights(&mut self) -> Lights {
            Lights {
                screen: Some("intel_backlight".into()),
                keyboard: Some("samsung-galaxybook::kbd_backlight".into()),
            }
        }
    }

    fn make_writable(path: &Path) {
        if path.exists() {
            fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
        }
    }

    fn apply(root: &Path, change: &Map<String, Value>) {
        for (relative, value) in change {
            let path = root.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            match value {
                Value::String(text) => {
                    make_writable(&path);
                    fs::write(&path, text).unwrap();
                }
                Value::Object(file) => {
                    if let Some(text) = file.get("text").and_then(Value::as_str) {
                        make_writable(&path);
                        fs::write(&path, text).unwrap();
                    }
                    let mode = u32::try_from(file["mode"].as_u64().unwrap()).unwrap();
                    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
                }
                _ => fs::remove_file(&path).unwrap_or_default(),
            }
        }
    }

    fn clock_of(case: &Value) -> Clock {
        Clock {
            mono: case["clock"]["mono"].as_f64().unwrap(),
            boot: case["clock"]["boot"].as_f64().unwrap(),
            wall: case["clock"]["wall"].as_f64().unwrap(),
        }
    }

    fn start(base: &Path, case: &Value) -> (Fake, Daemon) {
        fs::remove_dir_all(base).unwrap_or_default();
        let (root, state) = (base.join("root"), base.join("state"));
        for dir in [
            "sys/class/power_supply",
            "sys/class/typec",
            "sys/class/hwmon",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        fs::create_dir_all(&state).unwrap();
        apply(&root, case["files"].as_object().unwrap());
        type_the_recorded_batteries(&root);
        if case.get("state").is_some() {
            fs::write(state.join("power.json"), case["state"].to_string()).unwrap();
        }
        let health = json_lines(case["health"].as_array().unwrap());
        if !health.is_empty() {
            fs::write(state.join("power-health.jsonl"), health).unwrap();
        }
        let mut fake = Fake {
            sys: Sys::new(root, state.clone(), state),
            eta: Eta::default(),
            clock: clock_of(case),
            effects: Vec::new(),
            screen: case["screen"].as_str().unwrap().into(),
            panel_open: case["panel_open"].as_bool().unwrap(),
        };
        let mut daemon = Daemon::new(&mut fake, PerformanceFlag::Down, Levels::default());
        daemon.start(&mut fake);
        (fake, daemon)
    }

    fn step(fake: &mut Fake, daemon: &mut Daemon, case: &Value) {
        fake.effects.clear();
        let root = fake.sys.root.clone();
        apply(&root, case["change"].as_object().unwrap());
        type_the_recorded_batteries(&root);
        fake.clock = clock_of(case);
        fake.panel_open = case["panel_open"].as_bool().unwrap();
        let woke = Woke {
            power_supply_event: case["power"].as_bool().unwrap(),
            profile_notified: case["notified"].as_bool().unwrap(),
            sleep_logged: false,
        };
        daemon.turn(fake, woke);
    }

    fn assert_matches(fake: &Fake, daemon: &Daemon, case: &Value) {
        let scenario = &case["scenario"];
        let clock = fake.clock;
        assert_eq!(
            Value::Array(fake.effects.clone()),
            case["effects"],
            "effects, scenario {scenario} at {clock:?}"
        );
        assert_eq!(
            daemon.json(),
            case["daemon"],
            "daemon, scenario {scenario} at {clock:?}"
        );
        assert_eq!(
            daemon.last_profile,
            case["last"].as_str().unwrap(),
            "scenario {scenario}"
        );
    }

    struct RemovedOnDrop(PathBuf);

    impl Drop for RemovedOnDrop {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap_or_default();
        }
    }

    fn on_battery_in_balanced(base: &Path) -> (Fake, Daemon) {
        let case = json!({
            "files": {
                "sys/firmware/acpi/platform_profile": "balanced\n",
                "sys/firmware/acpi/platform_profile_choices": "low-power balanced performance\n",
                "sys/class/power_supply/ADP1/type": "Mains\n",
                "sys/class/power_supply/ADP1/online": "0\n",
            },
            "health": [],
            "screen": "bad",
            "panel_open": false,
            "clock": {"mono": 5000.0, "boot": 9000.0, "wall": 1_795_000_000.0},
        });
        start(base, &case)
    }

    fn a_game_hold_comes_and_goes(fake: &mut Fake, daemon: &mut Daemon) {
        daemon.follow_performance_flag(fake, PerformanceFlag::Up);
        assert_eq!(fake.sys.profile(), GAME_PROFILE);
        daemon.follow_performance_flag(fake, PerformanceFlag::Down);
        assert_eq!(fake.sys.profile(), "balanced");
    }

    fn popups_after_low_power_is_set_outside(fake: &mut Fake, daemon: &mut Daemon) -> Vec<Value> {
        fake.effects.clear();
        fs::write(
            fake.sys.root.join("sys/firmware/acpi/platform_profile"),
            "low-power\n",
        )
        .unwrap();
        daemon.turn(fake, PROFILE_NOTIFIED);
        fake.effects
            .iter()
            .filter(|effect| effect[0] == "osd")
            .cloned()
            .collect()
    }

    const PROFILE_NOTIFIED: Woke = Woke {
        power_supply_event: false,
        profile_notified: true,
        sleep_logged: false,
    };

    const POWER_SOURCE_CHANGED: Woke = Woke {
        power_supply_event: true,
        profile_notified: false,
        sleep_logged: false,
    };

    const SLEEP_LOGGED: Woke = Woke {
        power_supply_event: false,
        profile_notified: false,
        sleep_logged: true,
    };

    fn culprit_notices_after_a_sleep_logged(
        fake: &mut Fake,
        daemon: &mut Daemon,
        kernel_log: &str,
    ) -> Vec<Value> {
        fake.effects.clear();
        let folder = fake.sys.path(sys::SLEEP_LOG_FOLDER);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(sys::SLEEP_LOG_FILE), kernel_log).unwrap();
        daemon.turn(fake, SLEEP_LOGGED);
        fake.effects
            .iter()
            .filter(|effect| effect[0] == "notify" && effect[5] == SLEEP_CULPRIT_TAG)
            .cloned()
            .collect()
    }

    const SLOW_WIFI: &str = "mars-sleep: suspend
[9.1] iwlwifi 0000:00:14.3: PM: pci_pm_resume returned 0 after 52100000 usecs\n";
    const SLOW_DISK: &str = "mars-sleep: suspend
[9.1] nvme 0000:03:00.0: PM: pci_pm_resume returned 0 after 3000000 usecs\n";
    const REFUSING_USB: &str = "mars-sleep: suspend
[9.1] xhci_hcd 0000:00:14.0: PM: failed to suspend async: error -16\n";
    const CLEAN: &str = "mars-sleep: suspend\n[9.1] PM: suspend exit\n";

    #[test]
    fn a_slow_wake_is_told_once_per_device_until_a_clean_sleep_and_a_failed_sleep_every_time() {
        let base =
            std::env::temp_dir().join(format!("mars-core-power-culprit-{}", std::process::id()));
        let _removed = RemovedOnDrop(base.clone());
        let (mut fake, mut daemon) = on_battery_in_balanced(&base);
        let slow_wifi = json!([
            "notify",
            "Slow to wake",
            "iwlwifi (0000:00:14.3) took 52 s to wake",
            SLEEP_ICON,
            "normal",
            SLEEP_CULPRIT_TAG
        ]);
        let mut told = |log| culprit_notices_after_a_sleep_logged(&mut fake, &mut daemon, log);
        assert_eq!(told(SLOW_WIFI), [slow_wifi]);
        assert_eq!(told(SLOW_WIFI), [] as [Value; 0]);
        assert_eq!(told(SLOW_DISK).len(), 1);
        assert_eq!(told(SLOW_WIFI), [] as [Value; 0]);
        assert_eq!(told(REFUSING_USB).len(), 1);
        assert_eq!(told(REFUSING_USB).len(), 1);
        assert_eq!(told(CLEAN), [] as [Value; 0]);
        assert_eq!(told(SLOW_WIFI).len(), 1);
    }

    #[test]
    fn a_mode_set_outside_pops_up_after_a_game_hold_that_changed_nothing() {
        let base =
            std::env::temp_dir().join(format!("mars-core-power-hold-seen-{}", std::process::id()));
        let _removed = RemovedOnDrop(base.clone());
        let (mut fake, mut daemon) = on_battery_in_balanced(&base);
        a_game_hold_comes_and_goes(&mut fake, &mut daemon);
        daemon.turn(&mut fake, PROFILE_NOTIFIED);
        assert_eq!(
            popups_after_low_power_is_set_outside(&mut fake, &mut daemon),
            [json!(["osd", "low-power"])]
        );
    }

    #[test]
    fn a_mode_set_outside_pops_up_when_it_overtakes_the_daemons_own_write() {
        let base = std::env::temp_dir().join(format!(
            "mars-core-power-hold-overtaken-{}",
            std::process::id()
        ));
        let _removed = RemovedOnDrop(base.clone());
        let (mut fake, mut daemon) = on_battery_in_balanced(&base);
        a_game_hold_comes_and_goes(&mut fake, &mut daemon);
        assert_eq!(
            popups_after_low_power_is_set_outside(&mut fake, &mut daemon),
            [json!(["osd", "low-power"])]
        );
    }

    fn plug(fake: &mut Fake, daemon: &mut Daemon, online: &str) {
        set_adapter(fake, online);
        daemon.turn(fake, POWER_SOURCE_CHANGED);
    }

    fn set_adapter(fake: &Fake, online: &str) {
        let adapter = fake.sys.root.join("sys/class/power_supply/ADP1/online");
        fs::write(adapter, online).unwrap();
    }

    fn set_mode_outside(fake: &mut Fake, daemon: &mut Daemon, profile: &str) {
        fs::write(fake.sys.path(sys::PROFILE), profile).unwrap();
        daemon.turn(fake, PROFILE_NOTIFIED);
    }

    #[test]
    fn each_power_source_gets_back_the_mode_last_set_on_it() {
        let base =
            std::env::temp_dir().join(format!("mars-core-power-kept-{}", std::process::id()));
        let _removed = RemovedOnDrop(base.clone());
        let (mut fake, mut daemon) = on_battery_in_balanced(&base);
        set_mode_outside(&mut fake, &mut daemon, "low-power");
        plug(&mut fake, &mut daemon, "1\n");
        assert_eq!(fake.sys.profile(), "performance", "nothing kept yet");
        set_mode_outside(&mut fake, &mut daemon, "balanced");
        plug(&mut fake, &mut daemon, "0\n");
        assert_eq!(fake.sys.profile(), "low-power");
        plug(&mut fake, &mut daemon, "1\n");
        assert_eq!(fake.sys.profile(), "balanced");
    }

    #[test]
    fn a_mode_the_firmware_sets_as_the_charger_goes_in_is_not_kept() {
        let base =
            std::env::temp_dir().join(format!("mars-core-power-firmware-{}", std::process::id()));
        let _removed = RemovedOnDrop(base.clone());
        let (mut fake, mut daemon) = on_battery_in_balanced(&base);
        set_adapter(&fake, "1\n");
        set_mode_outside(&mut fake, &mut daemon, "low-power");
        daemon.turn(&mut fake, POWER_SOURCE_CHANGED);
        assert_eq!(fake.sys.profile(), "performance");
        plug(&mut fake, &mut daemon, "0\n");
        assert_eq!(fake.sys.profile(), "balanced");
    }

    #[test]
    fn the_daemon_against_its_recorded_cases() {
        let base =
            std::env::temp_dir().join(format!("mars-core-power-daemon-{}", std::process::id()));
        let _removed = RemovedOnDrop(base.clone());
        let mut running: Option<(Fake, Daemon)> = None;
        let mut cases = 0;
        for line in GOLDENS.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case["case"] == "start" {
                running = Some(start(&base, &case));
            } else {
                let (fake, daemon) = running.as_mut().unwrap();
                step(fake, daemon, &case);
            }
            let (fake, daemon) = running.as_ref().unwrap();
            assert_matches(fake, daemon, &case);
            cases += 1;
        }
        assert!(cases > 500, "{cases}");
    }
}
