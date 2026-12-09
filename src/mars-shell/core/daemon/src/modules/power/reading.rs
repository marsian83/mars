use jiff::tz::TimeZone;
use serde_json::{Map, Value};

use super::info::{self, Eta, Info, Limit, ReadTime};
use super::sys::{SwitchState, Sys};
use super::view::{self, EnergySample};
use crate::util::py;

#[derive(Clone, Default)]
pub(super) struct ModeContext {
    pub(super) ac: bool,
    pub(super) state: Map<String, Value>,
    pub(super) choices: Vec<String>,
    pub(super) writable: bool,
}

pub(super) struct Reading {
    pub(super) context: ModeContext,
    pub(super) info: Option<Info>,
    pub(super) profile: String,
    pub(super) limit: Limit,
    pub(super) limit_supported: bool,
    pub(super) switches: Vec<SwitchState>,
    pub(super) mode_label: &'static str,
    pub(super) details: Option<bool>,
    pub(super) panel: Option<PanelReading>,
}

pub(super) fn details_open(state: &Map<String, Value>, own: Option<bool>) -> bool {
    own.unwrap_or_else(|| state.get("details_open").is_some_and(py::truthy))
}

pub(super) struct PanelReading {
    pub(super) temp: Option<f64>,
    pub(super) energy: Option<EnergySample>,
    pub(super) details: Option<PanelDetails>,
}

pub(super) struct PanelDetails {
    pub(super) charger: Option<String>,
    pub(super) health_trend: Option<String>,
    pub(super) history_if_due: Option<Vec<Value>>,
}

#[derive(Clone, Copy)]
pub(super) struct Want {
    pub(super) panel: bool,
    pub(super) history: bool,
    pub(super) details: Option<bool>,
}

pub(super) fn read_all(
    sys: &Sys,
    eta: &mut Eta,
    want: Want,
    tz: &TimeZone,
    at: ReadTime,
) -> Reading {
    let energy = want
        .panel
        .then(|| sys.package_energy())
        .flatten()
        .map(|reading| EnergySample {
            at: at.mono,
            counters: reading.counters,
        });
    let state = sys.load_state();
    let info = info::battery_info(sys, eta, at);
    let profile = sys.profile();
    let mut r = Reading {
        limit: sys.saved_limit(&state),
        limit_supported: sys.limit_path().is_some(),
        switches: sys.firmware_switches(),
        mode_label: info::mode(&profile).map_or("", |m| m.label),
        details: want.details,
        profile,
        info,
        context: ModeContext {
            ac: sys.on_ac(),
            choices: sys.profile_choices(),
            writable: sys.profile_writable(),
            state,
        },
        panel: None,
    };
    if want.panel {
        let open = details_open(&r.context.state, want.details);
        let details =
            (open && r.info.is_some()).then(|| read_details(sys, want, tz, r.context.ac, at.wall));
        r.panel = Some(PanelReading {
            temp: sys.cpu_temp(),
            energy,
            details,
        });
    }
    r
}

fn read_details(sys: &Sys, want: Want, tz: &TimeZone, ac: bool, wall: f64) -> PanelDetails {
    let today = view::today(wall, tz);
    PanelDetails {
        charger: if ac {
            sys.charger().map(|c| c.label)
        } else {
            None
        },
        health_trend: view::health_trend(&sys.load_jsonl("power-health.jsonl"), today),
        history_if_due: want
            .history
            .then(|| sys.load_history(info::HISTORY_SPAN, wall)),
    }
}
