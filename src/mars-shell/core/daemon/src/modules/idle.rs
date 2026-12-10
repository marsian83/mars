mod machine;
mod steps;

use std::path::{Path, PathBuf};

use mars_core_proto::Kind;
use serde_json::{Value, json};

use crate::hub::{Follower, Hub};
use crate::mailbox::{Cmd, CmdError};
use crate::module::{BoxFuture, Ctx, Module};
use crate::util::atomic_file::written_if_changed;
use crate::modules::theme::choice::Choice;
use crate::modules::theme::settings_file::{
    BATTERY, BATTERY_SAVER_BELOW, BATTERY_WARN_AT, BatterySetting, Entry, IDLE, IDLE_LID,
    IdleSetting,
};
use crate::modules::theme::trial::{Mode, SettingsFiles};
use crate::util::charge::{self, Levels, SAVER_BELOW_CHOICES, WARN_AT_CHOICES};
use crate::util::user_manager::UserManager;
use crate::util::xdg;
use machine::Machine;
use steps::Steps;

pub(in crate::modules) const TOPIC: &str = "idle";
pub(crate) const PRINT_DEFAULT_STEPS: &str = "--print-idle-steps";
const LISTENERS_FILE: &str = "hypr/idle-steps.conf";
const HYPRIDLE: &str = "hypridle.service";
const CHOICES: &str = "choices";
const VIRTUAL_MACHINE: &str = "virtual_machine";
const LIDS: Choice = Choice {
    key: IDLE_LID,
    names: &["sleep", "lock", "nothing"],
    default: "sleep",
};

pub(super) struct Idle;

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
            let (chosen, battery, has_battery, machine) = tokio::task::spawn_blocking(move || {
                let settings = saved.in_effect_or_default();
                (
                    settings.idle,
                    settings.battery,
                    charge::has_battery(),
                    Machine::detected(),
                )
            })
            .await?;
            let mut idle = Choices {
                files,
                chosen,
                battery,
                has_battery,
                machine,
            };
            if ctx.acting().is_ok()
                && let Err(error) = idle.hypridle_follows().await
            {
                log::warn!("idle: {}", error.msg);
            }
            idle.publish(&ctx);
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

struct Choices {
    files: SettingsFiles,
    chosen: IdleSetting,
    battery: BatterySetting,
    has_battery: bool,
    machine: Machine,
}

impl Choices {
    fn publish(&self, ctx: &Ctx) {
        let mut published = Steps::in_effect(&self.chosen, self.machine).published();
        published[IDLE_LID] = LIDS.in_effect(self.chosen.lid.as_deref()).into();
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
        let steps_asked = Steps::asked(args);
        let mut entries = if steps_asked {
            let before = Steps::in_effect(&self.chosen, self.machine);
            before.changed_by(args)?.entries_changed_from(before)
        } else {
            Vec::new()
        };
        let lid = args.get(IDLE_LID);
        if let Some(lid) = lid {
            entries.push((IDLE_LID, LIDS.entry(lid)?));
        }
        let battery = args
            .get(BATTERY)
            .map(|asked| self.battery_entries(asked))
            .transpose()?;
        if !steps_asked && lid.is_none() && battery.is_none() {
            return Err(CmdError::bad_request(
                "dim, lock, screen_off, sleep, lid or battery".into(),
            ));
        }
        if !entries.is_empty() {
            self.written(IDLE, entries).await?;
        }
        if let Some(battery) = battery {
            self.written(BATTERY, battery).await?;
        }
        if steps_asked {
            self.hypridle_follows().await?;
        }
        Ok(())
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
        self.battery = settings.battery;
        Ok(())
    }

    async fn hypridle_follows(&self) -> Result<(), CmdError> {
        let text = Steps::in_effect(&self.chosen, self.machine).hypridle_text();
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
pub(crate) fn default_steps_text() -> String {
    Steps::in_effect(&IdleSetting::default(), Machine::detected()).hypridle_text()
}

fn listeners_path() -> PathBuf {
    xdg::config().join(LISTENERS_FILE)
}

fn levels_of(battery: &BatterySetting) -> Levels {
    Levels::chosen(battery.warn_at, battery.saver_below)
}

#[must_use]
fn saved_battery_levels(core_dir: &Path) -> Levels {
    levels_of(&SettingsFiles::of(core_dir).in_effect_or_default().battery)
}

#[must_use]
fn chosen_battery_levels(hub: &Hub, core_dir: &Path) -> Levels {
    battery_levels(hub.get(TOPIC).as_ref()).unwrap_or_else(|| saved_battery_levels(core_dir))
}

pub(in crate::modules) async fn starting_battery_levels(ctx: &Ctx) -> Levels {
    let (hub, dir) = (ctx.hub.clone(), ctx.opts.dir.clone());
    tokio::task::spawn_blocking(move || chosen_battery_levels(&hub, &dir))
        .await
        .unwrap_or_default()
}

#[must_use]
fn battery_levels(idle: Option<&Value>) -> Option<Levels> {
    let battery = idle?.get(BATTERY);
    let level = |key: &str| battery.and_then(|battery| battery.get(key)?.as_i64());
    Some(Levels::chosen(
        level(BATTERY_WARN_AT),
        level(BATTERY_SAVER_BELOW),
    ))
}

pub(in crate::modules) struct ChosenLevel<T> {
    topic: Follower,
    hub: Hub,
    now: T,
    of: fn(Levels) -> T,
}

impl<T: Copy + PartialEq> ChosenLevel<T> {
    pub(in crate::modules) async fn follow(ctx: &Ctx, of: fn(Levels) -> T) -> ChosenLevel<T> {
        let topic = ctx.hub.follow(&[TOPIC]);
        let now = of(starting_battery_levels(ctx).await);
        ChosenLevel {
            topic,
            hub: ctx.hub.clone(),
            now,
            of,
        }
    }

    #[must_use]
    pub(in crate::modules) fn now(&self) -> T {
        self.now
    }

    pub(in crate::modules) async fn changed(&mut self) -> Option<T> {
        self.topic.changed_topics().await;
        let chosen = (self.of)(battery_levels(self.hub.get(TOPIC).as_ref())?);
        if chosen == self.now {
            return None;
        }
        self.now = chosen;
        Some(chosen)
    }
}

#[must_use]
pub(in crate::modules) fn warn_at(levels: Levels) -> i64 {
    levels.warn_at
}
