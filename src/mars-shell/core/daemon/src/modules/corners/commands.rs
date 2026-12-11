use serde_json::{Value, json};

use super::TOPIC;
use super::defaults::{Defaults, defaults};
use super::level::{CHOICES, Level, UnknownLevel};
use super::shown::state_of;
use crate::mailbox::CmdError;
use crate::module::Ctx;
use crate::modules::theme::settings_file::{CORNER_LEVEL, CORNER_WEBSITES, CORNERS, Entry};
use crate::modules::theme::trial::{Mode, SettingsFiles};

const LARGEST_PX: i64 = 64;

pub(super) type Changes =
    for<'args> fn(&Defaults, &'args Value) -> Result<Vec<(&'args str, Entry)>, CmdError>;

pub(super) fn size_changes<'args>(
    defaults: &Defaults,
    args: &'args Value,
) -> Result<Vec<(&'args str, Entry)>, CmdError> {
    let names = || {
        defaults
            .sizes
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    };
    let asked = args
        .as_object()
        .filter(|asked| !asked.is_empty())
        .ok_or_else(|| CmdError::bad_request(format!("name a corner: {}", names())))?;
    asked
        .iter()
        .map(|(name, value)| {
            if !defaults.sizes.contains_key(name) {
                return Err(CmdError::bad_request(format!(
                    "no corner {name} (one of {})",
                    names()
                )));
            }
            if value.is_null() {
                return Ok((name.as_str(), Entry::Absent));
            }
            value
                .as_i64()
                .filter(|px| (0..=LARGEST_PX).contains(px))
                .map(|px| (name.as_str(), Entry::Integer(px)))
                .ok_or_else(|| {
                    CmdError::bad_request(format!(
                        "{name}: whole pixels from 0 to {LARGEST_PX}, or null for the default"
                    ))
                })
        })
        .collect()
}

pub(super) fn level_change<'args>(
    _defaults: &Defaults,
    args: &'args Value,
) -> Result<Vec<(&'args str, Entry)>, CmdError> {
    let level: Level = args
        .get(CORNER_LEVEL)
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::bad_request(format!("name a level: {CHOICES}")))?
        .parse()
        .map_err(|error: UnknownLevel| CmdError::bad_request(error.to_string()))?;
    let entry = match level {
        Level::Default => Entry::Absent,
        Level::Sharp | Level::Rounder => Entry::Text(level.name().to_string()),
    };
    Ok(vec![(CORNER_LEVEL, entry)])
}

pub(super) fn websites_change<'args>(
    _defaults: &Defaults,
    args: &'args Value,
) -> Result<Vec<(&'args str, Entry)>, CmdError> {
    let square = args
        .get(CORNER_WEBSITES)
        .and_then(Value::as_bool)
        .ok_or_else(|| CmdError::bad_request("websites: true or false".to_string()))?;
    let entry = if square {
        Entry::Flag(true)
    } else {
        Entry::Absent
    };
    Ok(vec![(CORNER_WEBSITES, entry)])
}

fn written(files: &SettingsFiles, args: &Value, changes: Changes) -> Result<Value, CmdError> {
    let failed = |error: &dyn std::error::Error| CmdError::new("failed", error.to_string());
    let defaults = defaults().map_err(|error| failed(&error))?;
    let entries = changes(&defaults, args)?;
    let settings = files
        .written(Mode::Save, CORNERS, &entries)
        .map_err(|error| failed(&error))?;
    Ok(state_of(&defaults, &settings.corners))
}

pub(super) async fn changed(
    ctx: &Ctx,
    files: &SettingsFiles,
    args: &Value,
    changes: Changes,
) -> Result<(), CmdError> {
    ctx.acting()?;
    let files = files.clone();
    let args = args.clone();
    let state = tokio::task::spawn_blocking(move || written(&files, &args, changes))
        .await
        .map_err(|error| CmdError::new("internal", error.to_string()))??;
    ctx.state(TOPIC, state);
    ctx.hub.tell("theme", "theme.apply", json!({}));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::defaults::defaults_in;
    use super::*;

    fn defaults() -> Defaults {
        defaults_in(&"power = 4\nwindow = 12\ncard = 24\n".parse().unwrap())
    }

    #[test]
    fn websites_on_is_written_and_off_leaves_the_default() {
        let on = json!({"websites": true});
        let off = json!({"websites": false});
        assert_eq!(
            websites_change(&defaults(), &on).unwrap(),
            [("websites", Entry::Flag(true))]
        );
        assert_eq!(
            websites_change(&defaults(), &off).unwrap(),
            [("websites", Entry::Absent)]
        );
        assert!(websites_change(&defaults(), &json!({"websites": "yes"})).is_err());
    }

    #[test]
    fn a_change_is_whole_pixels_in_range_or_null_for_the_default() {
        let args = json!({"card": 36, "window": null});
        assert_eq!(
            size_changes(&defaults(), &args).unwrap(),
            [("card", Entry::Integer(36)), ("window", Entry::Absent)]
        );
        for wrong in [
            json!({}),
            json!({"gone": 4}),
            json!({"card": 2.5}),
            json!({"card": -1}),
            json!({"card": LARGEST_PX + 1}),
            json!({"card": "36"}),
        ] {
            assert_eq!(
                size_changes(&defaults(), &wrong).unwrap_err().code,
                "bad_request",
                "{wrong}"
            );
        }
    }

    #[test]
    fn a_level_is_written_by_name_and_default_by_leaving_it_out() {
        assert_eq!(
            level_change(&defaults(), &json!({"level": "sharp"})).unwrap(),
            [(CORNER_LEVEL, Entry::Text("sharp".into()))]
        );
        assert_eq!(
            level_change(&defaults(), &json!({"level": "default"})).unwrap(),
            [(CORNER_LEVEL, Entry::Absent)]
        );
        for wrong in [json!({}), json!({"level": "round"}), json!({"level": 1})] {
            assert_eq!(
                level_change(&defaults(), &wrong).unwrap_err().code,
                "bad_request",
                "{wrong}"
            );
        }
    }
}
