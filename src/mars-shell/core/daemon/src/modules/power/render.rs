use std::time::Duration;

use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::info::ReadTime;
use super::reading::{Reading, details_open};
use super::view::{self, EnergySample};
use crate::util::charge::Levels;
use crate::util::py;

const HISTORY_REREAD_EVERY: Duration = Duration::from_mins(1);

#[derive(Default)]
pub(super) struct PanelMemory {
    pub(super) cpu_last: Option<EnergySample>,
    pub(super) history: Vec<Value>,
    pub(super) history_at: Option<f64>,
}

impl PanelMemory {
    pub(super) fn history_due(&self, t: f64) -> bool {
        self.history_at
            .is_none_or(|at| t - at > HISTORY_REREAD_EVERY.as_secs_f64())
    }
}

pub(super) struct Rendered {
    pub(super) states: Vec<(&'static str, Value)>,
    pub(super) firmware: Vec<Value>,
    pub(super) details_closed: bool,
}

pub(super) fn render(
    r: Reading,
    mem: &mut PanelMemory,
    tz: &TimeZone,
    at: ReadTime,
    levels: Levels,
) -> Rendered {
    let context = &r.context;
    let once = context.state.get("full_once").is_some_and(py::truthy);
    let mut states = vec![
        (
            "power.battery",
            view::battery(r.info.as_ref(), context.ac, r.mode_label, levels.warn_at),
        ),
        (
            "power.mode",
            view::mode(
                &context.choices,
                &r.profile,
                context.ac,
                &context.state,
                context.writable,
            ),
        ),
        ("power.limit", view::limit(r.limit_supported, r.limit, once)),
    ];
    let mut details_closed = false;
    if let Some(panel) = r.panel {
        let modes_section_shown = !context.choices.is_empty();
        if modes_section_shown {
            states.push((
                "power.cpu",
                json!({"text": view::cpu_line(panel.energy, panel.temp, &mut mem.cpu_last)}),
            ));
        }
        match (panel.details, &r.info) {
            (Some(details), Some(info)) => {
                if let Some(history) = details.history_if_due {
                    mem.history = history;
                    mem.history_at = Some(at.mono);
                }
                states.push((
                    "power.details",
                    json!({
                        "open": true,
                        "history": mem.history,
                        "charger": details.charger,
                        "last_sleep": view::sleep_text(context.state.get("last_sleep"), at.wall, tz),
                        "capacity": view::capacity_text(info, details.health_trend.as_deref()),
                    }),
                ));
            }
            _ => details_closed = !details_open(&context.state, r.details),
        }
    }
    Rendered {
        states,
        firmware: view::firmware(&r.switches),
        details_closed,
    }
}
