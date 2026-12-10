use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde_json::{Value, json};

use super::night_setting::{Kelvin, NightSetting, Schedule};
use super::night_socket::{self, Told};
use super::night_state::{Clock, NightState, Words};
use crate::hub::Hub;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::util::atomic_file::written_if_changed;
use crate::modules::theme::settings_file::{NIGHTLIGHT, NIGHTLIGHT_SCHEDULE, NIGHTLIGHT_WARMTH};
use crate::modules::theme::trial::{Mode, SettingsFiles};
use crate::util::xdg;

const NIGHT_LIGHT: &str = "mars-nightlight";
const CONF_FILE: &str = "mars/nightlight.conf";
pub(super) const REGION: &str = "region";

#[derive(Clone, Debug)]
pub(super) struct NightShown {
    setting: NightSetting,
    clock: Clock,
}

impl NightShown {
    #[must_use]
    pub(super) fn published(&self, runtime: &Path) -> Value {
        let state = NightState::read(runtime);
        let words = state
            .map(|state| state.words(&self.clock, self.setting.schedule, Timestamp::now()))
            .unwrap_or_default();
        let mut published = NightState::published(state.as_ref(), &words);
        if let (Some(shown), Value::Object(chosen)) =
            (published.as_object_mut(), self.setting.published())
        {
            shown.extend(chosen);
        }
        published
    }
}

pub(super) struct NightLight {
    files: SettingsFiles,
    setting: NightSetting,
    clock: Clock,
}

fn conf_path() -> PathBuf {
    xdg::state().join(CONF_FILE)
}

fn clock_in(hub: &Hub) -> Clock {
    let region = hub.get(REGION);
    let zone = region
        .as_ref()
        .and_then(|region| region.get("time_zone"))
        .and_then(Value::as_str)
        .filter(|zone| !zone.is_empty())
        .map(str::to_string);
    let hours24 = region
        .as_ref()
        .and_then(|region| region.get("hours24"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Clock::new(zone, hours24)
}

fn internal(error: &impl ToString) -> CmdError {
    CmdError::new("internal", error.to_string())
}

impl NightLight {
    pub(super) async fn start(ctx: &Ctx) -> anyhow::Result<NightLight> {
        let files = SettingsFiles::of(&ctx.opts.dir);
        let saved = files.clone();
        let setting = tokio::task::spawn_blocking(move || {
            NightSetting::in_effect(&saved.in_effect_or_default().nightlight)
        })
        .await?;
        Ok(NightLight {
            files,
            setting,
            clock: clock_in(&ctx.hub),
        })
    }

    #[must_use]
    pub(super) fn shown(&self) -> NightShown {
        NightShown {
            setting: self.setting,
            clock: self.clock.clone(),
        }
    }

    pub(super) fn clock_changed(&mut self, hub: &Hub) -> bool {
        let clock = clock_in(hub);
        let changed = clock != self.clock;
        self.clock = clock;
        changed
    }

    pub(super) async fn daemon_follows(&self, runtime: &Path) -> Result<(), CmdError> {
        let text = self.setting.conf_text();
        let path = conf_path();
        let runtime = runtime.to_path_buf();
        tokio::task::spawn_blocking(move || {
            let written = written_if_changed(&path, &text)
                .map_err(|error| CmdError::new("failed", format!("{}: {error}", path.display())))?;
            if written && let Err(error) = night_socket::tell(&runtime, &Told::Reload) {
                log::info!("display: {NIGHT_LIGHT} not told to reload: {error}");
            }
            Ok(())
        })
        .await
        .map_err(|error| internal(&error))?
    }

    pub(super) async fn set(&mut self, args: &Value, runtime: &Path) -> Result<Value, CmdError> {
        let (changed, entries) = self.setting.changed_by(args)?;
        if args.get(NIGHTLIGHT_SCHEDULE).is_some() && changed.schedule == Schedule::Sunset {
            let runtime = runtime.to_path_buf();
            let state = tokio::task::spawn_blocking(move || NightState::read(&runtime))
                .await
                .map_err(|error| internal(&error))?;
            if state.is_some_and(|state| !state.place_known) {
                return Err(CmdError::bad_request(
                    "schedule: sunset needs a time zone with a place".into(),
                ));
            }
        }
        let files = self.files.clone();
        let settings =
            tokio::task::spawn_blocking(move || files.written(Mode::Save, NIGHTLIGHT, &entries))
                .await
                .map_err(|error| internal(&error))?
                .map_err(|error| CmdError::new("failed", error.to_string()))?;
        self.setting = NightSetting::in_effect(&settings.nightlight);
        self.daemon_follows(runtime).await?;
        Ok(json!({}))
    }

    pub(super) async fn preview(args: &Value, runtime: &Path) -> Result<Value, CmdError> {
        let kelvin = Kelvin::asked(args.get(NIGHTLIGHT_WARMTH))?;
        let runtime = runtime.to_path_buf();
        tokio::task::spawn_blocking(move || {
            night_socket::tell(&runtime, &Told::Preview(kelvin.get()))
        })
        .await
        .map_err(|error| internal(&error))?
        .map_err(|error| CmdError::new("failed", format!("{NIGHT_LIGHT}: {error}")))?;
        Ok(json!({}))
    }

    pub(super) async fn switch(args: &Value, runtime: &Path) -> Result<Value, CmdError> {
        let on = args
            .get("on")
            .and_then(Value::as_bool)
            .ok_or_else(|| CmdError::bad_request("on: true or false".into()))?;
        let runtime = runtime.to_path_buf();
        tokio::task::spawn_blocking(move || night_socket::tell(&runtime, &Told::Switch(on)))
            .await
            .map_err(|error| internal(&error))?
            .map_err(|error| CmdError::unavailable(format!("{NIGHT_LIGHT}: {error}")))?;
        Ok(json!({}))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct NightLightNow {
    pub on: bool,
    pub stated: String,
}

fn schedule_in(hub: &Hub) -> Schedule {
    hub.get("display")
        .as_ref()
        .and_then(|display| display["nightlight"][NIGHTLIGHT_SCHEDULE].as_str())
        .and_then(|name| name.parse().ok())
        .unwrap_or(Schedule::Custom)
}

impl NightLightNow {
    #[must_use]
    pub(crate) fn read(runtime: &Path, hub: &Hub) -> Option<NightLightNow> {
        let state = NightState::read(runtime)?;
        let Words { stated, .. } = state.words(&clock_in(hub), schedule_in(hub), Timestamp::now());
        Some(NightLightNow {
            on: state.on,
            stated,
        })
    }

    #[must_use]
    pub(crate) fn in_topic(display: &Value) -> Option<NightLightNow> {
        let shown = display.get("nightlight")?;
        Some(NightLightNow {
            on: shown.get("on")?.as_bool()?,
            stated: shown
                .get("stated")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        })
    }
}
