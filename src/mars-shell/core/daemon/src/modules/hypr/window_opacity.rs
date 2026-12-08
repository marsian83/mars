use std::collections::BTreeMap;
use std::io;

use serde_json::Value;

use super::overview::shown;
use super::socket::query;
use super::socket::query_each;
use crate::util::py;

const SOLID: f64 = 1.0;
const WHOLE_SCREEN: i64 = 2;
const ASKS_A_WINDOW: usize = 3;
const ALWAYS_SOLID: RuleOpacity = RuleOpacity {
    factor: SOLID,
    alone: true,
};
const FOCUSED_AGE: i64 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DrawnAs {
    Fullscreen,
    Focused,
    Other,
}

impl DrawnAs {
    fn of(client: &Value) -> Self {
        if py::int_of(client.get("fullscreen")) & WHOLE_SCREEN != 0 {
            Self::Fullscreen
        } else if client.get("focusHistoryID").and_then(Value::as_i64) == Some(FOCUSED_AGE) {
            Self::Focused
        } else {
            Self::Other
        }
    }

    fn rule_prop(self) -> &'static str {
        match self {
            Self::Fullscreen => "opacity_fullscreen",
            Self::Focused => "opacity",
            Self::Other => "opacity_inactive",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Glass {
    pub focused: f64,
    pub others: f64,
    pub fullscreen: f64,
}

impl Glass {
    async fn read() -> Self {
        let (focused, others, fullscreen) = tokio::join!(
            query("getoption decoration:active_opacity"),
            query("getoption decoration:inactive_opacity"),
            query("getoption decoration:fullscreen_opacity"),
        );
        let number = |answer: io::Result<Value>| {
            py::number(answer.ok().as_ref().and_then(|a| a.get("float")), SOLID)
        };
        Self {
            focused: number(focused),
            others: number(others),
            fullscreen: number(fullscreen),
        }
    }

    fn of(self, drawn: DrawnAs) -> f64 {
        match drawn {
            DrawnAs::Fullscreen => self.fullscreen,
            DrawnAs::Focused => self.focused,
            DrawnAs::Other => self.others,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct RuleOpacity {
    pub factor: f64,
    pub alone: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct WindowOpacities {
    pub glass: Glass,
    pub rules: BTreeMap<String, RuleOpacity>,
}

impl WindowOpacities {
    pub(super) async fn read(clients: &Value) -> Self {
        let (glass, rules) = tokio::join!(Glass::read(), rules_of(clients));
        Self { glass, rules }
    }

    #[must_use]
    pub(super) fn of(&self, client: &Value) -> f64 {
        let glass = self.glass.of(DrawnAs::of(client));
        match client["address"].as_str().and_then(|a| self.rules.get(a)) {
            Some(rule) if rule.alone => rule.factor,
            Some(rule) => rule.factor * glass,
            None => glass,
        }
    }
}

async fn rules_of(clients: &Value) -> BTreeMap<String, RuleOpacity> {
    let mut asked = Vec::new();
    let mut asks = Vec::new();
    let all = clients.as_array().into_iter().flatten();
    for client in all.filter(|client| shown(client)) {
        let Some(address) = client["address"].as_str() else {
            continue;
        };
        let prop = DrawnAs::of(client).rule_prop();
        asks.push(format!("getprop address:{address} {prop}"));
        asks.push(format!("getprop address:{address} {prop}_override"));
        asks.push(format!("getprop address:{address} opaque"));
        asked.push((address, prop));
    }
    let answers = query_each(&asks)
        .await
        .inspect_err(|error| log::warn!("Hyprland: window rule opacities: {error}"))
        .unwrap_or_default();
    let answered = asked.into_iter().zip(answers.chunks_exact(ASKS_A_WINDOW));
    let mut rules = BTreeMap::new();
    for ((address, prop), answer) in answered {
        let [Some(factor), Some(alone), Some(opaque)] = answer else {
            continue;
        };
        let rule = if py::flag(opaque.get("opaque"), false) {
            ALWAYS_SOLID
        } else {
            RuleOpacity {
                factor: py::number(factor.get(prop), SOLID),
                alone: py::flag(alone.get(format!("{prop}_override")), false),
            }
        };
        rules.insert(address.to_string(), rule);
    }
    rules
}
