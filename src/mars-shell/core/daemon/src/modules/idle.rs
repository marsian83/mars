mod asked;
mod hibernation;
mod lock_screen;
mod machine;
mod once_locked;
mod power_button;
mod shut_lid;
mod steps;

use std::path::PathBuf;

use mars_core_proto::Kind;
use serde_json::{Value, json};

use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::modules::theme::settings_file::{
    BATTERY, BATTERY_SAVER_BELOW, BATTERY_WARN_AT, BatterySetting, Entry, IDLE, IDLE_LID,
    IDLE_ONCE_LOCKED, IDLE_POWER_BUTTON, IdleSetting, LOCK_SCREEN, LockScreenSetting,
};
use crate::modules::theme::trial::{Mode, SettingsFiles};
use crate::util::atomic_file::written_if_changed;
use crate::util::charge::{self, SAVER_BELOW_CHOICES, WARN_AT_CHOICES};
use crate::util::user_manager::UserManager;
use crate::util::{system_root, xdg};
use asked::levels_of;
use hibernation::{HIBERNATE_AFTER, Hibernation};
use machine::Machine;
use shut_lid::SHUT_LIDS;
use steps::{StepSets, Steps, Supplies};

pub use asked::{ChosenLevel, ShutLids, battery_levels_now, power_button, shut_lids, warn_at};
pub use power_button::PowerButton;
pub use shut_lid::ShutAlone;
pub use steps::PoweredBy;

pub const TOPIC: &str = "idle";
pub const PRINT_DEFAULT_STEPS: &str = "--print-idle-steps";
const LISTENERS_FILE: &str = "hypr/idle-steps.conf";
const HYPRIDLE: &str = "hypridle.service";
const CHOICES: &str = "choices";
const VIRTUAL_MACHINE: &str = "virtual_machine";
const USAGE: &str = "on_battery, on_charger, power_button, once_locked, hibernate_after, \
                     lock_screen or battery";
const HAS_LID: &str = "has_lid";

pub struct Idle;

impl Module for Idle {
    fn id(&self) -> &'static str {
        "idle"
    }

    fn topics(&self) -> Vec<(String, Kind)> {
        vec![(TOPIC.into(), Kind::State)]
    }

    fn latest_key(&self, _verb: &str, _args: &Value) -> Option<String> {
        None
    }

    fn run(&self, ctx: Ctx) -> BoxFuture {
        Box::pin(async move {
            let files = SettingsFiles::of(&ctx.opts.dir);
            let saved = files.clone();
            let (chosen, lock_screen, battery, has_battery, has_lid, machine, hibernation) =
                tokio::task::spawn_blocking(move || {
                    let settings = saved.in_effect_or_default();
                    let root = system_root();
                    let has_battery = charge::has_battery();
                    (
                        settings.idle,
                        settings.lock_screen,
                        settings.battery,
                        has_battery,
                        mars_power_state::lid::is_present(&root),
                        Machine::detected(),
                        Hibernation::of_machine(&root, has_battery),
                    )
                })
                .await?;
            let mut idle = Choices {
                files,
                chosen,
                lock_screen,
                battery,
                has_battery,
                has_lid,
                machine,
                hibernation,
            };
            if ctx.acting().is_ok()
                && let Err(error) = idle.hypridle_follows().await
            {
                log::warn!("idle: {}", error.msg);
            }
            idle.publish(&ctx);
            if ctx.acting().is_ok() && ctx.reaches_the_session() {
                ctx.spawn(once_locked::darken_the_lock(ctx.clone()));
            }
            loop {
                let cmd = ctx.cmd().await;
                match cmd.verb.as_str() {
                    "idle.set" => idle.set(&ctx, cmd).await,
                    verb => cmd
                        .reply
                        .err(CmdError::unknown(format!("no command {verb}"))),
                }
            }
        })
    }
}

struct Change {
    table: &'static str,
    entries: Vec<(&'static str, Entry)>,
}

struct Choices {
    files: SettingsFiles,
    chosen: IdleSetting,
    lock_screen: LockScreenSetting,
    battery: BatterySetting,
    has_battery: bool,
    has_lid: bool,
    machine: Machine,
    hibernation: Option<Hibernation>,
}

impl Choices {
    fn step_sets(&self) -> StepSets {
        StepSets::in_effect(
            &self.chosen,
            self.machine,
            Supplies::of_machine(self.has_battery),
        )
    }

    fn publish(&self, ctx: &Ctx) {
        let sets = self.step_sets();
        let mut published = sets.published();
        for powered_by in PoweredBy::EACH {
            if sets.of(powered_by).is_some() {
                published[powered_by.key()][IDLE_LID] =
                    shut_lid::name_in_effect(&self.chosen, powered_by).into();
            }
        }
        published[HAS_LID] = self.has_lid.into();
        published[IDLE_POWER_BUTTON] =
            power_button::in_effect(self.chosen.power_button.as_deref(), self.has_battery).into();
        published[IDLE_ONCE_LOCKED] = once_locked::in_effect(self.chosen.once_locked).into();
        published[LOCK_SCREEN] = lock_screen::published(&self.lock_screen);
        if let Some(hibernation) = &self.hibernation {
            published[HIBERNATE_AFTER] = hibernation.after().into();
        }
        published[VIRTUAL_MACHINE] = (self.machine == Machine::Virtual).into();
        if self.has_battery {
            let levels = levels_of(&self.battery);
            published[BATTERY] = json!({
                BATTERY_WARN_AT: levels.warn_at,
                BATTERY_SAVER_BELOW: levels.saver_below,
                CHOICES: {
                    BATTERY_WARN_AT: WARN_AT_CHOICES,
                    BATTERY_SAVER_BELOW: SAVER_BELOW_CHOICES,
                },
            });
        }
        ctx.state(TOPIC, published);
    }

    async fn set(&mut self, ctx: &Ctx, cmd: Cmd) {
        let done = self.applied(ctx, &cmd.args).await;
        self.publish(ctx);
        cmd.reply.send(done.map(|()| json!({})));
    }

    async fn applied(&mut self, ctx: &Ctx, args: &Value) -> Result<(), CmdError> {
        ctx.acting()?;
        let mut changes = self.sources_changed(args)?;
        changes.extend(self.button_and_lock_changed(args)?);
        if let Some(asked) = args.get(LOCK_SCREEN) {
            changes.push(Change {
                table: LOCK_SCREEN,
                entries: lock_screen::entries(asked)?,
            });
        }
        if let Some(asked) = args.get(BATTERY) {
            changes.push(Change {
                table: BATTERY,
                entries: self.battery_entries(asked)?,
            });
        }
        let hibernate_after = args.get(HIBERNATE_AFTER);
        if changes.is_empty() && hibernate_after.is_none() {
            return Err(CmdError::bad_request(USAGE.into()));
        }
        if let Some(asked) = hibernate_after {
            let Some(hibernation) = &mut self.hibernation else {
                return Err(CmdError::bad_request(
                    "this machine doesn't hibernate".into(),
                ));
            };
            hibernation.change(asked).await?;
        }
        for Change { table, entries } in changes {
            if !entries.is_empty() {
                self.written(table, entries).await?;
            }
        }
        self.hypridle_follows().await
    }

    fn button_and_lock_changed(&self, args: &Value) -> Result<Option<Change>, CmdError> {
        let mut entries = Vec::new();
        if let Some(asked) = args.get(IDLE_POWER_BUTTON) {
            let button = power_button::choice(self.has_battery).entry(asked)?;
            entries.push((IDLE_POWER_BUTTON, button));
        }
        if let Some(asked) = args.get(IDLE_ONCE_LOCKED) {
            entries.push((IDLE_ONCE_LOCKED, once_locked::entry(asked)?));
        }
        Ok((!entries.is_empty()).then_some(Change {
            table: IDLE,
            entries,
        }))
    }

    fn sources_changed(&self, args: &Value) -> Result<Vec<Change>, CmdError> {
        let sets = self.step_sets();
        let mut changes = Vec::new();
        for powered_by in PoweredBy::EACH {
            let Some(asked) = args.get(powered_by.key()) else {
                continue;
            };
            let Some(before) = sets.of(powered_by) else {
                return Err(CmdError::bad_request("this machine has no battery".into()));
            };
            let lid = asked.get(IDLE_LID);
            let mut entries = if lid.is_none() || Steps::asked(asked) {
                before.changed_by(asked)?.entries_changed_from(before)
            } else {
                Vec::new()
            };
            if let Some(lid) = lid {
                entries.push((IDLE_LID, SHUT_LIDS.entry(lid)?));
            }
            changes.push(Change {
                table: powered_by.table(),
                entries,
            });
        }
        Ok(changes)
    }

    fn battery_entries(&self, asked: &Value) -> Result<Vec<(&'static str, Entry)>, CmdError> {
        let usage = || {
            CmdError::bad_request(format!(
                "battery: {{warn_at: one of {WARN_AT_CHOICES:?}; saver_below: one of {SAVER_BELOW_CHOICES:?}}}"
            ))
        };
        if !self.has_battery {
            return Err(CmdError::bad_request("this machine has no battery".into()));
        }
        let mut entries = Vec::new();
        for (key, choices) in [
            (BATTERY_WARN_AT, &WARN_AT_CHOICES[..]),
            (BATTERY_SAVER_BELOW, &SAVER_BELOW_CHOICES[..]),
        ] {
            let Some(level) = asked.get(key) else {
                continue;
            };
            let level = level
                .as_i64()
                .filter(|level| choices.contains(level))
                .ok_or_else(usage)?;
            entries.push((key, Entry::Integer(level)));
        }
        if entries.is_empty() {
            return Err(usage());
        }
        Ok(entries)
    }

    async fn written(
        &mut self,
        table: &'static str,
        entries: Vec<(&'static str, Entry)>,
    ) -> Result<(), CmdError> {
        let files = self.files.clone();
        let settings =
            tokio::task::spawn_blocking(move || files.written(Mode::Save, table, &entries))
                .await
                .map_err(|error| CmdError::new("internal", error.to_string()))?
                .map_err(|error| CmdError::new("failed", error.to_string()))?;
        self.chosen = settings.idle;
        self.lock_screen = settings.lock_screen;
        self.battery = settings.battery;
        Ok(())
    }

    async fn hypridle_follows(&self) -> Result<(), CmdError> {
        let text = self.step_sets().hypridle_text();
        let path = listeners_path();
        let written_to = path.clone();
        let written = tokio::task::spawn_blocking(move || written_if_changed(&written_to, &text))
            .await
            .map_err(|error| CmdError::new("internal", error.to_string()))?
            .map_err(|error| CmdError::new("failed", format!("{}: {error}", path.display())))?;
        if !written {
            return Ok(());
        }
        let restart_failed =
            |error: zbus::Error| CmdError::new("failed", format!("restarting {HYPRIDLE}: {error}"));
        let manager = UserManager::shared().await.map_err(restart_failed)?;
        manager.try_restart(HYPRIDLE).await.map_err(restart_failed)
    }
}

#[must_use]
pub fn default_steps_text() -> String {
    StepSets::in_effect(
        &IdleSetting::default(),
        Machine::detected(),
        Supplies::of_machine(charge::has_battery()),
    )
    .hypridle_text()
}

fn listeners_path() -> PathBuf {
    xdg::config().join(LISTENERS_FILE)
}
