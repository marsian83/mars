use std::time::Duration;

use serde_json::Value;

use super::SAMPLE_EVERY;
use crate::util::battery::Unit;
use crate::util::py;

const TYPICAL_DRAIN_MIN_SPAN: Duration = Duration::from_mins(30);
const SAMPLE_GAP_TOLERANCE: f64 = 2.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChargeFlow {
    DrainingToLimit,
    Charging,
    Discharging,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Draw {
    pub flow: Option<ChargeFlow>,
    pub unit: Unit,
    pub rate: i64,
    pub remaining: f64,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Estimate {
    pub hours: f64,
    pub average_rate: f64,
}

#[derive(Clone, Copy, Debug)]
struct ShownEstimate {
    hours: f64,
    at: f64,
}

#[derive(Debug, Default)]
pub(crate) struct Eta {
    flow: Option<ChargeFlow>,
    unit: Option<Unit>,
    average_rate: Option<f64>,
    averaged_at: f64,
    shown: Option<ShownEstimate>,
}

const ETA_TIME_CONSTANT: Duration = Duration::from_mins(5);
const ETA_KEEP_BELOW: f64 = 0.05;
const ETA_KEEP_ABOVE: f64 = 0.10;

impl Eta {
    pub(super) fn estimate(
        &mut self,
        draw: Draw,
        t: f64,
        typical_drain: impl FnOnce() -> Option<f64>,
    ) -> Option<Estimate> {
        if draw.flow != self.flow || Some(draw.unit) != self.unit {
            self.flow = draw.flow;
            self.unit = Some(draw.unit);
            self.average_rate = None;
            self.averaged_at = t;
            self.shown = None;
            if draw.flow == Some(ChargeFlow::Discharging) {
                self.average_rate = typical_drain();
            }
        }
        draw.flow?;
        if draw.rate > 0 {
            self.average_in(draw.rate as f64, t);
        }
        let average_rate = self.average_rate.filter(|a| *a != 0.0)?;
        if draw.remaining <= 0.0 {
            return None;
        }
        let fresh = draw.remaining / average_rate;
        let hours = self.kept_estimate(fresh, t).unwrap_or_else(|| {
            self.shown = Some(ShownEstimate {
                hours: fresh,
                at: t,
            });
            fresh
        });
        Some(Estimate {
            hours,
            average_rate,
        })
    }

    fn average_in(&mut self, rate: f64, t: f64) {
        let weight = 1.0 - (-(t - self.averaged_at) / ETA_TIME_CONSTANT.as_secs_f64()).exp();
        self.average_rate = Some(match self.average_rate {
            None => rate,
            Some(average) => average + (rate - average) * weight,
        });
        self.averaged_at = t;
    }

    fn kept_estimate(&self, fresh: f64, t: f64) -> Option<f64> {
        let shown = self.shown?;
        let left = shown.hours - (t - shown.at) / 3600.0;
        let drift = (fresh - left) / left;
        (left > 0.0 && -ETA_KEEP_BELOW < drift && drift < ETA_KEEP_ABOVE).then_some(left)
    }
}

#[must_use]
pub(super) fn eta_seconds(hours: f64) -> i64 {
    let step_minutes = if hours < 1.0 { 5 } else { 10 };
    let minutes = (step_minutes * py::round(hours * 60.0 / step_minutes as f64)).max(step_minutes);
    minutes * 60
}

#[must_use]
pub(super) fn typical_drain(history: &[Value], full: i64) -> Option<f64> {
    let number = |s: &Value, k: &str| s.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let on_ac = |s: &Value| s.get("ac").is_some_and(py::truthy);
    let longest_gap = SAMPLE_GAP_TOLERANCE * SAMPLE_EVERY.as_secs_f64();
    let (mut lost_percent, mut seconds) = (0.0, 0.0);
    for pair in history.windows(2) {
        let (earlier, later) = (&pair[0], &pair[1]);
        let gap = number(later, "t") - number(earlier, "t");
        if !on_ac(earlier) && !on_ac(later) && 0.0 < gap && gap <= longest_gap {
            lost_percent += number(earlier, "c") - number(later, "c");
            seconds += gap;
        }
    }
    if seconds < TYPICAL_DRAIN_MIN_SPAN.as_secs_f64() || lost_percent <= 0.0 || full == 0 {
        return None;
    }
    Some(lost_percent / 100.0 * full as f64 / (seconds / 3600.0))
}
