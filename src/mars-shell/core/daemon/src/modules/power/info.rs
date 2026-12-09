use std::time::Duration;

#[cfg(test)]
use serde_json::Value;

use super::sys::Sys;
use crate::util::battery;
use crate::util::battery::Batteries;
use crate::util::battery::Unit;
use crate::util::py;

mod eta;
mod firmware;
mod glyphs;
mod limit;
mod modes;
mod sleep;

use eta::{ChargeFlow, Draw, eta_seconds, typical_drain};

pub(super) use eta::Eta;
pub(super) use firmware::{
    CHARGE_TYPE_CUSTOM, CHARGE_TYPE_STANDARD, ChargeTypes, FIRMWARE_SWITCHES, FirmwareSwitch,
    SwitchFile,
};
pub(super) use glyphs::{GLYPH_PLUGGED, GLYPHS, GLYPHS_CHARGING, glyph};
pub(super) use limit::{FULL, LIMIT_MIN, LIMIT_STEP, Limit, saved_whole_limit};
pub(super) use modes::{PoweredBy, mode, modes_without_firmware, resting_preference};
pub(super) use sleep::{sleep_drained, sleep_rate};

pub(super) const AC_PROFILE: &str = "performance";
pub(super) const SAMPLE_EVERY: Duration = Duration::from_mins(2);
pub(super) const HISTORY_SPAN: Duration = Duration::from_hours(24);
pub(super) const DEEP_ENOUGH: f64 = 0.9;
const HELD_MARGIN_PERCENT: f64 = 2.0;

#[derive(Clone, Copy, Debug)]
pub(super) struct ReadTime {
    pub mono: f64,
    pub wall: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Info {
    pub capacity: i64,
    pub status: String,
    pub seconds: Option<i64>,
    pub average_watts: f64,
    pub held: bool,
    pub limit: Limit,
    pub charging: bool,
    pub draining: bool,
    pub watts: f64,
    pub now: i64,
    pub full: i64,
    pub design: i64,
    pub cycles: i64,
    pub health: Option<i64>,
    pub unit: Unit,
    pub wear: Vec<Wear>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Wear {
    pub health: Option<i64>,
    pub cycles: Option<i64>,
}

impl Info {
    #[cfg(test)]
    pub(super) fn json(&self) -> Value {
        serde_json::json!({
            "capacity": self.capacity, "status": self.status, "limit": Value::from(self.limit),
            "charging": self.charging, "draining": self.draining, "watts": self.watts, "now": self.now,
            "full": self.full, "design": self.design, "cycles": self.cycles, "health": self.health,
        })
    }
}

pub(super) fn battery_info(sys: &Sys, eta: &mut Eta, at: ReadTime) -> Option<Info> {
    let batteries = sys.batteries()?;
    Some(info_from(sys, &batteries, eta, at))
}

fn info_from(sys: &Sys, batteries: &Batteries, eta: &mut Eta, at: ReadTime) -> Info {
    let capacity = batteries.percent();
    let status = status_now(sys, batteries.status());
    let gauge = batteries.gauge();
    let voltage = batteries.microvolts();
    let limit = limit_now(sys, batteries);
    let watts = batteries.watts();
    let draining = status == battery::CHARGING && capacity as f64 > limit.percent();
    let charging = status == battery::CHARGING && !draining;
    let flow = if draining {
        Some(ChargeFlow::DrainingToLimit)
    } else if charging {
        Some(ChargeFlow::Charging)
    } else {
        (status == battery::DISCHARGING).then_some(ChargeFlow::Discharging)
    };
    let draw = Draw {
        flow,
        unit: gauge.unit,
        rate: gauge.rate,
        remaining: remaining_amount(flow, gauge.now, limit.amount_at(gauge.full)),
    };
    let estimate = eta.estimate(draw, at.mono, || {
        typical_drain(&sys.load_history(HISTORY_SPAN * 2, at.wall), gauge.full)
    });
    let held =
        status == battery::NOT_CHARGING && capacity as f64 >= limit.percent() - HELD_MARGIN_PERCENT;
    Info {
        capacity,
        seconds: estimate.map(|e| eta_seconds(e.hours)),
        average_watts: estimate.map_or(watts, |e| gauge.unit.watts(e.average_rate, voltage)),
        held,
        status,
        limit,
        charging,
        draining,
        watts,
        now: gauge.now,
        full: gauge.full,
        design: gauge.design,
        cycles: batteries.most_cycles().unwrap_or(0),
        health: gauge.health_percent(),
        unit: gauge.unit,
        wear: batteries
            .each()
            .iter()
            .map(|battery| Wear {
                health: battery.gauge().health_percent(),
                cycles: battery.cycles(),
            })
            .collect(),
    }
}

fn limit_now(sys: &Sys, batteries: &Batteries) -> Limit {
    let firmware_limit = batteries
        .each()
        .iter()
        .find_map(|battery| battery.text("charge_control_end_threshold"));
    match firmware_limit.map(|limit| py::int(limit).unwrap_or(0)) {
        None => sys.saved_limit(&sys.load_state()),
        Some(0) => Limit::Int(100),
        Some(firmware_limit) => Limit::Int(firmware_limit),
    }
}

fn remaining_amount(flow: Option<ChargeFlow>, now: i64, target: f64) -> f64 {
    match flow {
        Some(ChargeFlow::DrainingToLimit) => now as f64 - target,
        Some(ChargeFlow::Charging) => target - now as f64,
        Some(ChargeFlow::Discharging) | None => now as f64,
    }
}

fn status_now(sys: &Sys, status: &str) -> String {
    let lags_the_adapter =
        [battery::CHARGING, battery::NOT_CHARGING, battery::FULL].contains(&status);
    if lags_the_adapter && !sys.on_ac() {
        return battery::DISCHARGING.into();
    }
    status.to_string()
}
