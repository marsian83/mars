use std::fs;
use std::ops::RangeInclusive;

use serde_json::{Map, Value, json};

use super::glass_presets::GlassPresets;
use crate::mailbox::CmdError;
use crate::modules::theme::choice::Choice;
use crate::modules::theme::settings_file::{
    Entry, GLASS, GLASS_BEND, GLASS_BLUR, GLASS_DARKEN, GLASS_FOCUSED, GLASS_OTHERS, GLASS_RIM,
    SOLID_APPS, WindowsSetting,
};

pub(super) const CUSTOM: &str = "custom";
const FOCUSED_RANGE: RangeInclusive<i64> = 50..=100;
const OTHERS_RANGE: RangeInclusive<i64> = 40..=100;
pub(super) const BLUR_RANGE: RangeInclusive<i64> = 0..=100;
pub(super) const DARKEN_RANGE: RangeInclusive<i64> = 0..=60;
pub(super) const BEND_RANGE: RangeInclusive<i64> = 0..=100;
pub(super) const MOST_GROUND: i64 = 100;
const GROUND_TENTHS_PER_OPACITY: i64 = 36;
const TENTHS: i64 = 10;
const LEAST_GROUND_WITH_BEND: i64 = 10;
const LEAST_GROUND_BLUR_ONLY: i64 = 45;
pub(super) const FULL_EDGE: i64 = 100;
pub(super) const MAX_SOLID_APPS: usize = 32;
const SHIPPED_SOLID_APPS_FILE: &str = "hypr/solid-apps";

pub(super) const GLASSES: Choice = Choice {
    key: GLASS,
    names: &["solid", "frosted", "clear", CUSTOM],
    default: "frosted",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Look {
    pub focused: i64,
    pub others: i64,
    pub blur: i64,
    pub darken: i64,
    pub bend: i64,
    pub rim: bool,
}

fn published_presets(presets: &GlassPresets, bend_installed: bool) -> Value {
    let numbers: Map<String, Value> = presets
        .windows
        .all()
        .iter()
        .map(|(name, look)| ((*name).to_string(), look.shown(presets, bend_installed)))
        .collect();
    Value::Object(numbers)
}

#[must_use]
pub(super) fn least_ground(bend_installed: bool) -> i64 {
    if bend_installed {
        LEAST_GROUND_WITH_BEND
    } else {
        LEAST_GROUND_BLUR_ONLY
    }
}

#[must_use]
pub(super) fn ground(presets: &GlassPresets, opacity: i64, bend_installed: bool) -> i64 {
    let frosted_ground = presets.panels.frosted.ground;
    let from_frosted = opacity - presets.windows.frosted.focused;
    let tenths = frosted_ground * TENTHS + from_frosted * GROUND_TENTHS_PER_OPACITY;
    (tenths + TENTHS / 2)
        .div_euclid(TENTHS)
        .clamp(least_ground(bend_installed), MOST_GROUND)
}

#[must_use]
pub(super) fn panel_edge(presets: &GlassPresets, panel_ground: i64) -> i64 {
    let clear_window_shows = MOST_GROUND - presets.windows.clear.focused;
    let panel_shows = (MOST_GROUND - panel_ground).max(clear_window_shows);
    (FULL_EDGE * clear_window_shows + panel_shows / 2).div_euclid(panel_shows)
}

impl Look {
    pub(super) fn in_effect(saved: &WindowsSetting, presets: &GlassPresets) -> Look {
        let number = |value: Option<i64>, fallback: i64, range: RangeInclusive<i64>| {
            value
                .unwrap_or(fallback)
                .clamp(*range.start(), *range.end())
        };
        let missing = presets
            .windows
            .named(GLASSES.in_effect(saved.glass.as_deref()))
            .unwrap_or(presets.windows.frosted);
        Look {
            focused: number(saved.glass_focused, missing.focused, FOCUSED_RANGE),
            others: number(saved.glass_others, missing.others, OTHERS_RANGE),
            blur: number(saved.glass_blur, missing.blur, BLUR_RANGE),
            darken: number(saved.glass_darken, missing.darken, DARKEN_RANGE),
            bend: number(saved.glass_bend, missing.bend, BEND_RANGE),
            rim: saved.glass_rim.unwrap_or(missing.rim),
        }
    }

    pub(super) fn after(
        saved: &WindowsSetting,
        presets: &GlassPresets,
        entries: &[(&str, Entry)],
    ) -> Look {
        let mut look = Look::in_effect(saved, presets);
        for (key, entry) in entries {
            match (*key, entry) {
                (GLASS_FOCUSED, Entry::Integer(number)) => look.focused = *number,
                (GLASS_OTHERS, Entry::Integer(number)) => look.others = *number,
                (GLASS_BLUR, Entry::Integer(number)) => look.blur = *number,
                (GLASS_DARKEN, Entry::Integer(number)) => look.darken = *number,
                (GLASS_BEND, Entry::Integer(number)) => look.bend = *number,
                (GLASS_RIM, Entry::Flag(on)) => look.rim = *on,
                _ => {}
            }
        }
        look
    }

    pub(super) fn published(
        self,
        saved: &WindowsSetting,
        presets: &GlassPresets,
        bend_installed: bool,
    ) -> Value {
        let mut glass = self.shown(presets, bend_installed);
        glass["choice"] = json!(GLASSES.in_effect(saved.glass.as_deref()));
        glass["bend_installed"] = json!(bend_installed);
        glass["presets"] = published_presets(presets, bend_installed);
        glass
    }

    pub(super) fn shown(self, presets: &GlassPresets, bend_installed: bool) -> Value {
        json!({
            "focused": self.focused,
            "others": self.others,
            "ground": ground(presets, self.focused, bend_installed),
            "others_ground": ground(presets, self.others, bend_installed),
            "blur": self.blur,
            "darken": self.darken,
            "bend": self.bend,
            "rim": self.rim,
        })
    }

    fn entries(self) -> [(&'static str, Entry); 6] {
        [
            (GLASS_FOCUSED, Entry::Integer(self.focused)),
            (GLASS_OTHERS, Entry::Integer(self.others)),
            (GLASS_BLUR, Entry::Integer(self.blur)),
            (GLASS_DARKEN, Entry::Integer(self.darken)),
            (GLASS_BEND, Entry::Integer(self.bend)),
            (GLASS_RIM, Entry::Flag(self.rim)),
        ]
    }
}

#[must_use]
pub(super) fn shipped_solid_apps() -> String {
    let path = mars_prefix::share().join(SHIPPED_SOLID_APPS_FILE);
    fs::read_to_string(&path).unwrap_or_else(|error| {
        log::warn!(
            "windows: no shipped always-solid apps in {}: {error}",
            path.display()
        );
        String::new()
    })
}

pub(super) fn solid_apps_in_effect(saved: &WindowsSetting, shipped: &str) -> Vec<String> {
    saved
        .solid_apps
        .as_deref()
        .unwrap_or(shipped)
        .split_whitespace()
        .map(String::from)
        .collect()
}

pub(super) fn entries(
    args: &Value,
    saved: &WindowsSetting,
    presets: &GlassPresets,
) -> Result<Vec<(&'static str, Entry)>, CmdError> {
    let mut entries = Vec::new();
    let asked = args
        .get(GLASS)
        .map(|name| GLASSES.entry(name))
        .transpose()?;
    let named_preset = match &asked {
        Some(Entry::Text(name)) => presets.windows.named(name),
        _ => None,
    };
    let mut look = named_preset.unwrap_or_else(|| Look::in_effect(saved, presets));
    let mut changed_by_number = false;
    for (key, range, slot) in [
        (GLASS_FOCUSED, FOCUSED_RANGE, &mut look.focused),
        (GLASS_OTHERS, OTHERS_RANGE, &mut look.others),
        (GLASS_BLUR, BLUR_RANGE, &mut look.blur),
        (GLASS_DARKEN, DARKEN_RANGE, &mut look.darken),
        (GLASS_BEND, BEND_RANGE, &mut look.bend),
    ] {
        if let Some(value) = args.get(key) {
            *slot = ranged(key, value, range)?;
            changed_by_number = true;
        }
    }
    if let Some(value) = args.get(GLASS_RIM) {
        look.rim = value
            .as_bool()
            .ok_or_else(|| CmdError::bad_request(format!("{GLASS_RIM}: true or false")))?;
        changed_by_number = true;
    }
    if changed_by_number {
        entries.push((GLASS, Entry::Text(CUSTOM.into())));
        entries.extend(look.entries());
    } else if let Some(choice) = asked {
        entries.push((GLASS, choice));
        if named_preset.is_some() {
            entries.extend(look.entries());
        }
    }
    if let Some(apps) = args.get(SOLID_APPS) {
        entries.push((SOLID_APPS, Entry::Text(solid_apps_text(apps)?)));
    }
    Ok(entries)
}

pub(super) fn ranged(
    key: &str,
    value: &Value,
    range: RangeInclusive<i64>,
) -> Result<i64, CmdError> {
    value
        .as_i64()
        .filter(|number| range.contains(number))
        .ok_or_else(|| {
            CmdError::bad_request(format!(
                "{key}: a whole number from {} to {}",
                range.start(),
                range.end()
            ))
        })
}

pub(super) fn is_window_class(class: &str) -> bool {
    !class.is_empty()
        && class
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '.' | '_' | '-'))
}

fn solid_apps_text(asked: &Value) -> Result<String, CmdError> {
    let wrong = || {
        CmdError::bad_request(format!(
            "{SOLID_APPS}: a list of window classes (letters, digits, dot, dash, underscore)"
        ))
    };
    let mut classes: Vec<&str> = Vec::new();
    for class in asked.as_array().ok_or_else(wrong)? {
        let class = class.as_str().ok_or_else(wrong)?;
        if !is_window_class(class) {
            return Err(wrong());
        }
        if !classes.contains(&class) {
            classes.push(class);
        }
    }
    if classes.len() > MAX_SOLID_APPS {
        return Err(CmdError::bad_request(format!(
            "{SOLID_APPS}: at most {MAX_SOLID_APPS} classes"
        )));
    }
    Ok(classes.join(" "))
}

#[cfg(test)]
mod tests;
