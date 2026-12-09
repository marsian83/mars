use std::ops::RangeInclusive;

use serde_json::{Map, Value, json};

use super::glass::{self, BEND_RANGE, CUSTOM, DARKEN_RANGE, Look, MOST_GROUND};
use crate::mailbox::CmdError;
use crate::modules::theme::choice::Choice;
use crate::modules::theme::settings_file::{
    Entry, PANEL_BEND, PANEL_DARKEN, PANEL_EDGE, PANEL_GLASS, PANEL_GROUND, PANEL_RIM,
    WindowsSetting,
};

const FOLLOW: &str = "follow";
const GROUND_RANGE: RangeInclusive<i64> = 10..=MOST_GROUND;

pub(super) const PANEL_GLASSES: Choice = Choice {
    key: PANEL_GLASS,
    names: &[FOLLOW, "solid", "frosted", "clear", CUSTOM],
    default: FOLLOW,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PanelLook {
    pub ground: i64,
    pub darken: i64,
    pub bend: i64,
    pub rim: bool,
}

const SOLID: PanelLook = PanelLook {
    ground: 100,
    darken: 0,
    bend: 0,
    rim: false,
};
const FROSTED: PanelLook = PanelLook {
    ground: 85,
    darken: 0,
    bend: 0,
    rim: false,
};
const CLEAR: PanelLook = PanelLook {
    ground: 10,
    darken: 50,
    bend: 100,
    rim: true,
};

const PRESETS: [(&str, PanelLook); 3] = [("solid", SOLID), ("frosted", FROSTED), ("clear", CLEAR)];

fn preset(name: &str) -> Option<PanelLook> {
    PRESETS
        .iter()
        .find(|(preset_name, _)| *preset_name == name)
        .map(|(_, look)| *look)
}

fn presets(bend_installed: bool) -> Value {
    let numbers: Map<String, Value> = PRESETS
        .iter()
        .map(|(name, look)| ((*name).to_string(), look.floored(bend_installed).numbers()))
        .collect();
    Value::Object(numbers)
}

fn choice_in_effect(saved: &WindowsSetting) -> &str {
    PANEL_GLASSES.in_effect(saved.panel_glass.as_deref())
}

impl PanelLook {
    fn following(windows: Look, bend_installed: bool) -> PanelLook {
        PanelLook {
            ground: glass::ground(windows.focused, bend_installed),
            darken: windows.darken,
            bend: windows.bend,
            rim: windows.rim,
        }
    }

    fn named(name: &str, windows: Look, bend_installed: bool) -> Option<PanelLook> {
        if name == FOLLOW {
            return Some(PanelLook::following(windows, bend_installed));
        }
        preset(name)
    }

    fn saved(saved: &WindowsSetting) -> PanelLook {
        let number = |value: Option<i64>, fallback: i64, range: RangeInclusive<i64>| {
            value
                .unwrap_or(fallback)
                .clamp(*range.start(), *range.end())
        };
        PanelLook {
            ground: number(saved.panel_ground, FROSTED.ground, GROUND_RANGE),
            darken: number(saved.panel_darken, FROSTED.darken, DARKEN_RANGE),
            bend: number(saved.panel_bend, FROSTED.bend, BEND_RANGE),
            rim: saved.panel_rim.unwrap_or(FROSTED.rim),
        }
    }

    pub(super) fn in_effect(saved: &WindowsSetting, bend_installed: bool) -> PanelLook {
        let look = if choice_in_effect(saved) == FOLLOW {
            PanelLook::following(Look::in_effect(saved), bend_installed)
        } else {
            PanelLook::saved(saved)
        };
        look.floored(bend_installed)
    }

    fn floored(self, bend_installed: bool) -> PanelLook {
        PanelLook {
            ground: self.ground.max(glass::least_ground(bend_installed)),
            ..self
        }
    }

    pub(super) fn published(self, saved: &WindowsSetting, bend_installed: bool) -> Value {
        let mut shown = self.numbers();
        shown["choice"] = json!(choice_in_effect(saved));
        shown["least_ground"] = json!(glass::least_ground(bend_installed));
        shown["presets"] = presets(bend_installed);
        shown
    }

    fn numbers(self) -> Value {
        json!({
            "ground": self.ground,
            "darken": self.darken,
            "bend": self.bend,
            "rim": self.rim,
        })
    }

    fn entries(self) -> [(&'static str, Entry); 5] {
        [
            (PANEL_GROUND, Entry::Integer(self.ground)),
            edge_entry(glass::panel_edge(self.ground)),
            (PANEL_DARKEN, Entry::Integer(self.darken)),
            (PANEL_BEND, Entry::Integer(self.bend)),
            (PANEL_RIM, Entry::Flag(self.rim)),
        ]
    }
}

pub(super) fn edge_out_of_step(saved: &WindowsSetting, bend_installed: bool) -> Option<i64> {
    let edge = glass::panel_edge(PanelLook::in_effect(saved, bend_installed).ground);
    (saved.panel_edge.unwrap_or(glass::FULL_EDGE) != edge).then_some(edge)
}

pub(super) fn edge_entry(edge: i64) -> (&'static str, Entry) {
    (PANEL_EDGE, Entry::Integer(edge))
}

pub(super) struct WindowsGlass {
    pub look: Look,
    pub bend_installed: bool,
}

pub(super) fn entries(
    args: &Value,
    saved: &WindowsSetting,
    windows: &WindowsGlass,
) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let asked = args
        .get(PANEL_GLASS)
        .map(|name| PANEL_GLASSES.entry(name))
        .transpose()?;
    let asked_name = match &asked {
        Some(Entry::Text(name)) => Some(name.as_str()),
        _ => None,
    };
    let choice = asked_name.unwrap_or_else(|| choice_in_effect(saved));
    let follows = choice == FOLLOW;
    let mut look = PanelLook::named(choice, windows.look, windows.bend_installed)
        .unwrap_or_else(|| PanelLook::in_effect(saved, windows.bend_installed));
    let changed_by_number = numbers_asked(args, &mut look)?;
    let mut entries = Vec::new();
    if changed_by_number {
        entries.push((PANEL_GLASS, Entry::Text(CUSTOM.into())));
        entries.extend(look.entries());
    } else if let Some(asked_choice) = asked {
        entries.push((PANEL_GLASS, asked_choice));
        entries.extend(look.entries());
    } else if follows && look != PanelLook::saved(saved) {
        entries.extend(look.entries());
    }
    Ok(entries)
}

fn numbers_asked(args: &Value, look: &mut PanelLook) -> Result<bool, CmdError> {
    let mut changed = false;
    for (key, range, slot) in [
        (PANEL_GROUND, GROUND_RANGE, &mut look.ground),
        (PANEL_DARKEN, DARKEN_RANGE, &mut look.darken),
        (PANEL_BEND, BEND_RANGE, &mut look.bend),
    ] {
        if let Some(value) = args.get(key) {
            *slot = glass::ranged(key, value, range)?;
            changed = true;
        }
    }
    if let Some(value) = args.get(PANEL_RIM) {
        look.rim = value
            .as_bool()
            .ok_or_else(|| CmdError::bad_request(format!("{PANEL_RIM}: true or false")))?;
        changed = true;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests;
