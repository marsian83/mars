use serde::Serialize;
use serde_json::{Value, json};

use super::defaults::{Defaults, Sizes, defaults};
use super::level::Level;
use crate::modules::theme::settings_file::CornersSetting;
use crate::modules::theme::trial::SettingsFiles;

const WINDOW: &str = "window";
const CARD: &str = "card";
const CONTROL: &str = "control";
const SMALL: &str = "small";

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Shown {
    level: Level,
    window: i64,
    card: i64,
    control: f64,
    small: f64,
    pill_limit: f64,
    control_share: f64,
    defaults: Sizes,
}

#[must_use]
fn in_effect(defaults: &Sizes, chosen: &Sizes) -> Sizes {
    defaults
        .iter()
        .map(|(name, default)| (name.clone(), *chosen.get(name).unwrap_or(default)))
        .collect()
}

fn px(sizes: &Sizes, name: &str) -> Option<f64> {
    sizes
        .get(name)
        .and_then(|px| i32::try_from(*px).ok())
        .map(f64::from)
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a corner is at most a few hundred px: a size up to 64 times a share up to 4"
)]
fn whole_px(px: f64) -> i64 {
    px.round() as i64
}

#[must_use]
pub(super) fn shown(defaults: &Defaults, chosen: &Sizes, level: Level) -> Option<Shown> {
    let sizes = in_effect(&defaults.sizes, chosen);
    let shares = defaults.shares(level);
    Some(Shown {
        level,
        window: whole_px(px(&sizes, WINDOW)? * shares.window),
        card: whole_px(px(&sizes, CARD)? * shares.card),
        control: px(&sizes, CONTROL)? * shares.controls,
        small: px(&sizes, SMALL)? * shares.controls,
        pill_limit: shares.pill_limit,
        control_share: shares.controls,
        defaults: sizes,
    })
}

fn level_of(setting: &CornersSetting) -> Level {
    let Some(name) = &setting.level else {
        return Level::Default;
    };
    name.parse().unwrap_or_else(|error| {
        log::warn!("settings.toml [corners]: {error}");
        Level::Default
    })
}

pub(super) fn state_of(defaults: &Defaults, setting: &CornersSetting) -> Value {
    shown(defaults, &setting.sizes, level_of(setting)).map_or_else(
        || {
            log::warn!("corners.toml lacks one of window, card, control and small");
            json!({})
        },
        |shown| {
            let mut state = json!(shown);
            state["websites"] = json!(setting.websites);
            state
        },
    )
}

pub(super) fn state_now(files: &SettingsFiles) -> Value {
    match defaults() {
        Ok(defaults) => state_of(&defaults, &files.in_effect_or_default().corners),
        Err(error) => {
            log::warn!("{error}");
            json!({})
        }
    }
}

#[cfg(test)]
mod tests {

    use super::super::defaults::defaults_in;
    use super::*;

    fn defaults() -> Defaults {
        defaults_in(
            &"power = 4\nwindow = 16\ncard = 22\ncontrol = 9\nsmall = 6\n\n[levels.sharp]\nwindow = 0.0\ncard = 0.0\ncontrols = 0.3\n\n[levels.rounder]\nwindow = 1.75\ncard = 1.45\ncontrols = 1.25\npill_limit = 0.38\n"
                .parse()
                .unwrap(),
        )
    }

    fn shown_json(chosen: &Sizes, level: Level) -> Value {
        serde_json::to_value(shown(&defaults(), chosen, level).unwrap()).unwrap()
    }

    #[test]
    fn a_chosen_size_replaces_its_default_and_unknown_ones_are_dropped() {
        let chosen = Sizes::from([("card".into(), 36), ("gone".into(), 3)]);
        assert_eq!(
            in_effect(&defaults().sizes, &chosen),
            Sizes::from([
                ("card".into(), 36),
                ("control".into(), 9),
                ("small".into(), 6),
                ("window".into(), 16),
            ])
        );
    }

    #[test]
    fn default_shows_the_sizes_with_no_pill_limit() {
        assert_eq!(
            shown_json(&Sizes::new(), Level::Default),
            json!({"level": "default", "window": 16, "card": 22, "control": 9.0, "small": 6.0,
                   "pillLimit": 0.5, "controlShare": 1.0,
                   "defaults": {"window": 16, "card": 22, "control": 9, "small": 6}})
        );
    }

    #[test]
    fn a_level_scales_what_default_has_including_a_chosen_size() {
        let chosen = Sizes::from([("window".into(), 14)]);
        assert_eq!(
            shown_json(&chosen, Level::Rounder),
            json!({"level": "rounder", "window": 25, "card": 32, "control": 11.25,
                   "small": 7.5, "pillLimit": 0.38, "controlShare": 1.25,
                   "defaults": {"window": 14, "card": 22, "control": 9, "small": 6}})
        );
        let sharp = shown_json(&chosen, Level::Sharp);
        assert_eq!((&sharp["window"], &sharp["card"]), (&json!(0), &json!(0)));
    }

    #[test]
    fn an_unknown_level_in_the_file_shows_default() {
        let setting = CornersSetting {
            sizes: Sizes::new(),
            level: Some("round".into()),
            websites: false,
        };
        assert_eq!(level_of(&setting), Level::Default);
    }

    #[test]
    fn the_state_says_whether_websites_are_square() {
        let setting = CornersSetting {
            level: Some("sharp".into()),
            websites: true,
            ..CornersSetting::default()
        };
        assert_eq!(state_of(&defaults(), &setting)["websites"], json!(true));
    }

    #[test]
    fn a_file_without_one_of_the_four_shows_nothing() {
        let mut defaults = defaults();
        defaults.sizes.remove("small");
        assert_eq!(shown(&defaults, &Sizes::new(), Level::Default), None);
    }
}
