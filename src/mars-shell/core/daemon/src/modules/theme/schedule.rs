mod clock;

use std::path::Path;

use serde_json::{Value, json};

use super::choosing::{self, Setting, THEME_TABLE, blocking, failed};
use super::schemes;
use super::settings_file::{self, Entry, ThemeChoice, ThemeSchedule};
use super::trial::{Mode, SettingsFiles};
use crate::args;
use crate::mailbox::{Cmd, CmdError};
use crate::module::Ctx;
pub(super) use clock::Clock;
use clock::{Period, Phase};

pub(super) const TOPIC: &str = "theme.schedule";
const MORNING: &str = "07:00";
const EVENING: &str = "19:00";
const DAY: &str = "catppuccin-latte";
const NIGHT: &str = "catppuccin-mocha";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Timing {
    Off,
    Sunset,
    Custom,
}

impl Timing {
    fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Sunset => "sunset",
            Self::Custom => "custom",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        [Self::Off, Self::Sunset, Self::Custom]
            .into_iter()
            .find(|timing| timing.name() == name)
    }
}

struct Schedule {
    timing: Timing,
    day: String,
    night: String,
    from: String,
    to: String,
    started: Option<i64>,
}

fn wall_time(value: &str) -> bool {
    let [tens, units, b':', b'0'..=b'5', b'0'..=b'9'] = value.as_bytes() else {
        return false;
    };
    matches!(
        (*tens, *units),
        (b'0'..=b'1', b'0'..=b'9') | (b'2', b'0'..=b'3')
    )
}

impl From<ThemeSchedule> for Schedule {
    fn from(saved: ThemeSchedule) -> Self {
        Self {
            timing: saved
                .mode
                .as_deref()
                .and_then(Timing::parse)
                .unwrap_or(Timing::Off),
            day: saved.day.unwrap_or_else(|| DAY.into()),
            night: saved.night.unwrap_or_else(|| NIGHT.into()),
            from: saved
                .from
                .filter(|s| wall_time(s))
                .unwrap_or_else(|| MORNING.into()),
            to: saved
                .to
                .filter(|s| wall_time(s))
                .unwrap_or_else(|| EVENING.into()),
            started: saved.started,
        }
    }
}

impl Schedule {
    async fn read(files: &SettingsFiles) -> Result<Self, CmdError> {
        let files = files.clone();
        blocking(move || {
            ThemeSchedule::read(files.in_effect())
                .map(Self::from)
                .map_err(failed)
        })
        .await
    }

    fn change(&mut self, ctx: &Ctx, change: &Value) -> Result<(), CmdError> {
        let fields = ["mode", "day", "night", "from", "to"];
        if !fields.iter().any(|key| change.get(key).is_some()) {
            return Err(CmdError::bad_request(
                "Choose a schedule, scheme or time".into(),
            ));
        }
        if change.get("mode").is_some() {
            self.timing = Timing::parse(args::text(change, "mode")?)
                .ok_or_else(|| CmdError::bad_request("mode: off, sunset or custom".into()))?;
        }
        for (key, destination) in [("from", &mut self.from), ("to", &mut self.to)] {
            if change.get(key).is_some() {
                let time = args::text(change, key)?;
                if !wall_time(time) {
                    return Err(CmdError::bad_request(format!("{key}: HH:MM")));
                }
                time.clone_into(destination);
            }
        }
        if self.from == self.to
            && (self.timing == Timing::Custom
                || change.get("from").is_some()
                || change.get("to").is_some())
        {
            return Err(CmdError::bad_request("Choose two different times".into()));
        }
        let listing = ctx.hub.get(schemes::SCHEMES_TOPIC).unwrap_or_default();
        for (key, destination) in [("day", &mut self.day), ("night", &mut self.night)] {
            if change.get(key).is_some() {
                args::text(change, key)?.clone_into(destination);
            } else if self.timing == Timing::Off {
                continue;
            }
            if !listing["schemes"].as_array().is_some_and(|known| {
                known
                    .iter()
                    .any(|scheme| scheme["id"] == destination.as_str())
            }) {
                return Err(CmdError::not_found(format!("No scheme {destination}")));
            }
        }
        Ok(())
    }

    async fn period(&self) -> Result<Option<Period>, CmdError> {
        let window = match self.timing {
            Timing::Off => return Ok(None),
            Timing::Sunset => "sunset".into(),
            Timing::Custom => format!("{}-{}", self.from, self.to),
        };
        Period::current(&window).await.map(Some)
    }

    fn publish(&self, ctx: &Ctx, period: Option<Period>, error: Option<&str>) {
        ctx.state(
            TOPIC,
            json!({
                "mode": self.timing.name(),
                "day": self.day,
                "night": self.night,
                "from": self.from,
                "to": self.to,
                "phase": period.map(|p| p.phase.name()),
                "next": period.map(|p| p.end),
                "error": error,
            }),
        );
    }

    fn entries(&self) -> Vec<(&'static str, Entry)> {
        vec![
            ("schedule", Entry::Text(self.timing.name().into())),
            ("day", Entry::Text(self.day.clone())),
            ("night", Entry::Text(self.night.clone())),
            ("from", Entry::Text(self.from.clone())),
            ("to", Entry::Text(self.to.clone())),
        ]
    }

    fn choice(&self, period: Period) -> ThemeChoice {
        let scheme = match period.phase {
            Phase::Day => &self.day,
            Phase::Night => &self.night,
        };
        ThemeChoice {
            scheme: Some(scheme.clone()),
            accent: None,
        }
    }
}

fn switch(
    source: &Path,
    files: &SettingsFiles,
    choice: &ThemeChoice,
    period: Period,
) -> Result<bool, CmdError> {
    let _lock = settings_file::locked_folder(&files.trial).map_err(failed)?;
    if files.trying() {
        return Ok(false);
    }
    let current = settings_file::read_settings(&files.saved).map_err(failed)?;
    let changed = current.theme.scheme != choice.scheme;
    let mut entries = choosing::entries_for(source, &files.saved, choice)?;
    entries.push(("period_start", Entry::Integer(period.start)));
    settings_file::update_table(&files.saved, THEME_TABLE, &entries).map_err(failed)?;
    Ok(changed)
}

impl Setting<'_> {
    async fn try_schedule(&mut self, change: &Value) -> Result<(), CmdError> {
        self.ctx.acting()?;
        let source = self.the_source()?.to_path_buf();
        let mut schedule = Schedule::read(self.files).await?;
        schedule.change(self.ctx, change)?;
        let period = schedule.period().await?;
        let pick = period.map(|p| schedule.choice(p));
        let mut entries = schedule.entries();
        entries.push((
            "period_start",
            period.map_or(Entry::Absent, |p| Entry::Integer(p.start)),
        ));
        let files = self.files.clone();
        let changed = blocking(move || {
            let current = files.read_in_effect().map_err(failed)?;
            let mut changed = false;
            if let Some(choice) = pick {
                changed = current.theme.scheme != choice.scheme;
                entries.extend(choosing::entries_for(&source, files.in_effect(), &choice)?);
            }
            files
                .written(Mode::Try, THEME_TABLE, &entries)
                .map_err(failed)?;
            Ok(changed)
        })
        .await?;
        self.shown.clock = Clock::default();
        schedule.publish(self.ctx, period, None);
        self.shown_now().await;
        if changed {
            self.applier.request(None);
            self.ctx
                .hub
                .tell("wallpaper", "wallpaper.reread", json!({}));
        }
        Ok(())
    }

    pub(super) async fn change_schedule(mut self, cmd: Cmd) {
        let result = self.try_schedule(&cmd.args).await;
        cmd.reply.send(result.map(|()| json!({})));
    }

    async fn due(&mut self, schedule: &Schedule) -> Result<bool, CmdError> {
        if schedule.timing == Timing::Off || self.ctx.acting().is_err() {
            schedule.publish(self.ctx, None, None);
            return Ok(false);
        }
        if let Err(error) = self.shown.clock.watch_zone() {
            log::warn!("watching the time zone: {error}");
        }
        let Some(period) = schedule.period().await? else {
            return Ok(false);
        };
        self.shown
            .clock
            .arm(period)
            .map_err(|error| CmdError::unavailable(format!("Setting the scheme timer: {error}")))?;
        let changed = if schedule.started == Some(period.start) {
            false
        } else {
            let files = self.files.clone();
            let source = self.the_source()?.to_path_buf();
            let choice = schedule.choice(period);
            blocking(move || switch(&source, &files, &choice, period)).await?
        };
        schedule.publish(self.ctx, Some(period), None);
        Ok(changed)
    }

    pub(super) async fn rescheduled(&mut self) -> bool {
        self.shown.clock = Clock::default();
        let schedule = match Schedule::read(self.files).await {
            Ok(schedule) => schedule,
            Err(error) => {
                Schedule::from(ThemeSchedule::default()).publish(self.ctx, None, Some(&error.msg));
                return false;
            }
        };
        if self.files.trying() {
            schedule.publish(self.ctx, None, None);
            return false;
        }
        match self.due(&schedule).await {
            Ok(changed) => changed,
            Err(error) => {
                schedule.publish(self.ctx, None, Some(&error.msg));
                false
            }
        }
    }

    pub(super) async fn switch_if_due(&mut self) {
        if self.rescheduled().await {
            self.shown_now().await;
            self.applier.request(None);
            self.ctx
                .hub
                .tell("wallpaper", "wallpaper.reread", json!({}));
        }
    }
}
