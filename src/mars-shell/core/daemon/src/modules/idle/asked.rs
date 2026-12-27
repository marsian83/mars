use std::path::Path;

use serde_json::Value;

use super::TOPIC;
use super::power_button::{self, PowerButton};
use super::shut_lid::{SHUT_LIDS, ShutAlone};
use super::steps::PoweredBy;
use crate::hub::{Follower, Hub};
use crate::module::Ctx;
use crate::modules::theme::settings_file::{
    BATTERY, BATTERY_SAVER_BELOW, BATTERY_WARN_AT, BatterySetting, IDLE_LID, IDLE_POWER_BUTTON,
};
use crate::modules::theme::trial::SettingsFiles;
use crate::util::charge::Levels;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShutLids {
    pub on_battery: ShutAlone,
    pub on_charger: ShutAlone,
}

impl ShutLids {
    #[must_use]
    pub fn while_powered_by(self, powered_by: PoweredBy) -> ShutAlone {
        match powered_by {
            PoweredBy::Battery => self.on_battery,
            PoweredBy::Charger => self.on_charger,
        }
    }

    fn published(idle: &Value) -> Option<ShutLids> {
        let of = |powered_by: PoweredBy| {
            let lid = idle.get(powered_by.key())?.get(IDLE_LID)?.as_str()?;
            Some(ShutAlone::named(SHUT_LIDS.in_effect(Some(lid))))
        };
        let on_charger = of(PoweredBy::Charger)?;
        Some(ShutLids {
            on_battery: of(PoweredBy::Battery).unwrap_or(on_charger),
            on_charger,
        })
    }

    fn saved(core_dir: &Path) -> ShutLids {
        let setting = SettingsFiles::of(core_dir).in_effect_or_default().idle;
        ShutLids {
            on_battery: ShutAlone::saved(&setting, PoweredBy::Battery),
            on_charger: ShutAlone::saved(&setting, PoweredBy::Charger),
        }
    }
}

#[must_use]
pub fn shut_lids(hub: &Hub, core_dir: &Path) -> ShutLids {
    hub.get(TOPIC)
        .as_ref()
        .and_then(ShutLids::published)
        .unwrap_or_else(|| ShutLids::saved(core_dir))
}

#[must_use]
pub fn power_button(hub: &Hub, core_dir: &Path, has_battery: bool) -> PowerButton {
    let published = hub
        .get(TOPIC)
        .and_then(|idle| idle.get(IDLE_POWER_BUTTON)?.as_str().map(String::from));
    let saved = published.or_else(|| {
        SettingsFiles::of(core_dir)
            .in_effect_or_default()
            .idle
            .power_button
    });
    PowerButton::named(power_button::in_effect(saved.as_deref(), has_battery))
}

pub(super) fn levels_of(battery: &BatterySetting) -> Levels {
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

pub async fn battery_levels_now(ctx: &Ctx) -> Levels {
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

pub struct ChosenLevel<T> {
    topic: Follower,
    hub: Hub,
    now: T,
    of: fn(Levels) -> T,
}

impl<T: Copy + PartialEq> ChosenLevel<T> {
    pub async fn follow(ctx: &Ctx, of: fn(Levels) -> T) -> ChosenLevel<T> {
        let topic = ctx.hub.follow(&[TOPIC]);
        let now = of(battery_levels_now(ctx).await);
        ChosenLevel {
            topic,
            hub: ctx.hub.clone(),
            now,
            of,
        }
    }

    #[must_use]
    pub fn now(&self) -> T {
        self.now
    }

    pub async fn changed(&mut self) -> Option<T> {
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
pub fn warn_at(levels: Levels) -> i64 {
    levels.warn_at
}
