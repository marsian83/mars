use serde_json::Map;
use serde_json::Value;

use super::super::model;
use super::limits::GRACE;
use super::network::Network;
use crate::util::py;

pub(super) fn text<'s>(state: &'s Map<String, Value>, key: &str) -> Option<&'s str> {
    state
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

pub(super) struct Seen<'files> {
    pub(super) state: &'files Map<String, Value>,
    pub(super) profiles: &'files [model::Profile],
    pub(super) now: f64,
}

impl Seen<'_> {
    pub(super) fn since_changed(&self) -> f64 {
        self.now - py::number(self.state.get("changed"), 0.0)
    }

    pub(super) fn settling(&self) -> bool {
        self.since_changed() < GRACE.as_secs_f64()
    }
}

pub(super) fn intention(w: &mut dyn Network, seen: &Seen, tunnel: Option<&str>) -> Option<String> {
    let now = seen.now;
    let mut intended = text(seen.state, "profile").map(String::from);
    let removed = intended
        .as_deref()
        .is_some_and(|i| !seen.profiles.iter().any(|p| p.name == i));
    if removed {
        w.save_state(vec![
            ("profile", Value::Null),
            ("auto_on", Value::Null),
            ("changed", now.into()),
        ]);
        intended = None;
    }
    if let Some(name) = tunnel.filter(|n| intended.as_deref() != Some(*n))
        && !seen.settling()
    {
        w.save_state(vec![
            ("profile", name.into()),
            ("last", name.into()),
            ("up_since", now.into()),
            ("changed", now.into()),
        ]);
        intended = Some(name.to_string());
    }
    intended
}

pub(super) fn restarted(w: &mut dyn Network, name: &str) -> bool {
    match w.restart(name) {
        Ok(()) => true,
        Err(e) => {
            let why = w.wg_error(name, e);
            w.log(&format!("restarting {name}: {why}"));
            false
        }
    }
}
