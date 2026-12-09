use std::fmt;

use serde_json::{Map, Value};

use crate::util::py;

pub(crate) const LIMIT_MIN: i64 = 50;
pub(crate) const FULL: i64 = 100;
pub(crate) const LIMIT_STEP: i64 = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Limit {
    Int(i64),
    Float(f64),
}

impl Limit {
    #[must_use]
    pub fn percent(self) -> f64 {
        match self {
            Limit::Int(i) => i as f64,
            Limit::Float(f) => f,
        }
    }

    #[must_use]
    pub(crate) fn whole(self) -> i64 {
        match self {
            Limit::Int(i) => i,
            Limit::Float(f) => py::round(f),
        }
    }

    pub(super) fn amount_at(self, full: i64) -> f64 {
        match self {
            Limit::Int(i) => full.saturating_mul(i) as f64 / 100.0,
            Limit::Float(f) => full as f64 * f / 100.0,
        }
    }
}

#[must_use]
pub(crate) fn saved_whole_limit(state: &Map<String, Value>) -> Option<i64> {
    let saved = state.get("charge_limit")?;
    saved.as_i64().or_else(|| saved.as_f64().map(py::round))
}

impl From<Limit> for Value {
    fn from(limit: Limit) -> Value {
        match limit {
            Limit::Int(i) => i.into(),
            Limit::Float(f) => f.into(),
        }
    }
}

impl fmt::Display for Limit {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Limit::Int(i) => write!(f, "{i}"),
            Limit::Float(x) => write!(f, "{}", py::stringify(&Value::from(*x))),
        }
    }
}
