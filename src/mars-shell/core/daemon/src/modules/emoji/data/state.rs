use std::collections::BTreeMap;

use serde_json::Value;
use serde_json::json;

use super::Emoji;
use crate::util::py;

const USES_KEPT: usize = 20;
const OLD_RECENT_USE_APART_SECONDS: f64 = 60.0;
pub(crate) const SKIN_TONES: std::ops::RangeInclusive<i64> = 1..=5;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct State {
    pub uses: BTreeMap<String, Vec<f64>>,
    pub tones: BTreeMap<String, i64>,
}

impl State {
    #[must_use]
    pub(crate) fn tone(&self, emoji: &Emoji) -> i64 {
        self.tones.get(&emoji.base).copied().unwrap_or(0)
    }

    pub(crate) fn count_use(&mut self, base: &str, now: f64) {
        let stamps = self.uses.entry(base.to_string()).or_default();
        stamps.push(now);
        let too_many = stamps.len().saturating_sub(USES_KEPT);
        stamps.drain(..too_many);
    }

    #[must_use]
    pub(crate) fn saved(&self) -> String {
        json!({"uses": self.uses, "tones": self.tones}).to_string()
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "truncated toward zero as Python's int() does; out-of-range values saturate"
)]
#[must_use]
pub(crate) fn int_toward_zero(number: f64) -> i64 {
    number.trunc() as i64
}

fn python_float(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        Value::String(text) => py::float(text),
        _ => None,
    }
}

fn python_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| {
            number
                .as_f64()
                .filter(|float| float.is_finite())
                .map(int_toward_zero)
        }),
        Value::Bool(flag) => Some(i64::from(*flag)),
        Value::String(text) => py::int(text),
        _ => None,
    }
}

#[must_use]
pub(crate) fn load_state(raw: &str, now: f64) -> State {
    let Ok(Value::Object(saved)) = serde_json::from_str::<Value>(raw) else {
        return State::default();
    };
    let mut state = State::default();
    if let Some(Value::Object(uses)) = saved.get("uses") {
        for (base, stamps) in uses {
            let Value::Array(stamps) = stamps else {
                continue;
            };
            let all: Vec<f64> = stamps.iter().filter_map(python_float).collect();
            let kept = all[all.len().saturating_sub(USES_KEPT)..].to_vec();
            state.uses.insert(base.clone(), kept);
        }
    }
    if let Some(Value::Array(recent)) = saved.get("recent") {
        for (rank, base) in recent.iter().enumerate() {
            let Some(base) = base.as_str() else {
                continue;
            };
            let minutes_ago = rank as f64 + 1.0;
            state
                .uses
                .entry(base.to_string())
                .or_insert_with(|| vec![now - OLD_RECENT_USE_APART_SECONDS * minutes_ago]);
        }
    }
    if let Some(Value::Object(tones)) = saved.get("tones") {
        for (base, tone) in tones {
            if let Some(tone) = python_int(tone).filter(|tone| SKIN_TONES.contains(tone)) {
                state.tones.insert(base.clone(), tone);
            }
        }
    }
    state
}
