use std::str::FromStr;

use serde::Deserialize;
use serde_json::Value;

use super::copilot_key::CopilotChoice;
use super::hyprland::Part;
use super::keyboard::{KeyboardAsk, Layout, MOST_LAYOUTS};
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::Entry;

pub(super) const KB_LAYOUT: &str = "kb_layout";
pub(super) const KB_VARIANT: &str = "kb_variant";
pub(super) const KB_OPTIONS: &str = "kb_options";
const LAYOUTS: &str = "layouts";
const SWITCH_WITH: &str = "switch_with";
const CAPS: &str = "caps";
pub(super) const COPILOT_KEY: &str = "copilot_key";
const FLAGS: [&str; 3] = [
    "natural_scroll_mouse",
    "natural_scroll_touchpad",
    "tap_to_click",
];
const HUNDREDTHS: f64 = 100.0;

struct Whole {
    key: &'static str,
    least: i64,
    most: i64,
}

struct Fraction {
    key: &'static str,
    least: f64,
    most: f64,
}

const REPEAT_RATE: Whole = Whole {
    key: "repeat_rate",
    least: 10,
    most: 80,
};
const REPEAT_DELAY: Whole = Whole {
    key: "repeat_delay",
    least: 150,
    most: 1000,
};
const POINTER_SPEED: Fraction = Fraction {
    key: "sensitivity",
    least: -1.0,
    most: 1.0,
};
const SCROLL_SPEED: Fraction = Fraction {
    key: "scroll_speed",
    least: 0.1,
    most: 2.0,
};

#[must_use]
pub(super) fn in_hundredths(number: f64) -> f64 {
    (number * HUNDREDTHS).round() / HUNDREDTHS
}

impl Whole {
    fn asked(&self, args: &Value) -> Result<Option<i64>, CmdError> {
        let Some(asked) = args.get(self.key) else {
            return Ok(None);
        };
        asked
            .as_i64()
            .filter(|whole| (self.least..=self.most).contains(whole))
            .map(Some)
            .ok_or_else(|| {
                CmdError::bad_request(format!(
                    "{}: a whole number from {} to {}",
                    self.key, self.least, self.most
                ))
            })
    }
}

impl Fraction {
    fn asked(&self, args: &Value) -> Result<Option<f64>, CmdError> {
        let Some(asked) = args.get(self.key) else {
            return Ok(None);
        };
        asked
            .as_f64()
            .filter(|number| (self.least..=self.most).contains(number))
            .map(|number| Some(in_hundredths(number)))
            .ok_or_else(|| {
                CmdError::bad_request(format!(
                    "{}: a number from {} to {}",
                    self.key, self.least, self.most
                ))
            })
    }
}

#[derive(Debug)]
pub(super) struct Asked {
    pub keyboard: KeyboardAsk,
    pub entries: Vec<(&'static str, Entry)>,
    pub sensitivity: Option<f64>,
    pub copilot_key: Option<CopilotChoice>,
}

impl Asked {
    pub(super) fn from_args(args: &Value) -> Result<Asked, CmdError> {
        let keyboard = KeyboardAsk {
            layouts: args.get(LAYOUTS).map(layouts_asked).transpose()?,
            switch_with: picked(args, SWITCH_WITH)?,
            caps: picked(args, CAPS)?,
        };
        let sensitivity = POINTER_SPEED.asked(args)?;
        let copilot_key = picked(args, COPILOT_KEY)?;
        let mut entries = Vec::new();
        for whole in [REPEAT_RATE, REPEAT_DELAY] {
            if let Some(asked) = whole.asked(args)? {
                entries.push((whole.key, Entry::Integer(asked)));
            }
        }
        if let Some(speed) = sensitivity {
            entries.push((POINTER_SPEED.key, Entry::Number(speed)));
        }
        if let Some(speed) = SCROLL_SPEED.asked(args)? {
            entries.push((SCROLL_SPEED.key, Entry::Number(speed)));
        }
        for key in FLAGS {
            match args.get(key) {
                None => {}
                Some(Value::Bool(on)) => entries.push((key, Entry::Flag(*on))),
                Some(_) => return Err(CmdError::bad_request(format!("{key}: true or false"))),
            }
        }
        if keyboard.is_empty() && entries.is_empty() && copilot_key.is_none() {
            return Err(CmdError::bad_request(format!(
                "{LAYOUTS}, {SWITCH_WITH}, {CAPS}, {}, {}, {}, {}, {} or {COPILOT_KEY}",
                REPEAT_RATE.key,
                REPEAT_DELAY.key,
                POINTER_SPEED.key,
                SCROLL_SPEED.key,
                FLAGS.join(", ")
            )));
        }
        Ok(Asked {
            keyboard,
            entries,
            sensitivity,
            copilot_key,
        })
    }

    #[must_use]
    pub(super) fn parts(&self) -> Vec<Part> {
        [
            (!self.keyboard.is_empty(), Part::Keymap),
            (!self.entries.is_empty(), Part::Feel),
            (self.copilot_key.is_some(), Part::CopilotKey),
        ]
        .into_iter()
        .filter_map(|(touched, part)| touched.then_some(part))
        .collect()
    }
}

fn picked<P: FromStr<Err = CmdError>>(args: &Value, key: &str) -> Result<Option<P>, CmdError> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::String(name)) => name.parse().map(Some),
        Some(_) => Err(CmdError::bad_request(format!("{key}: a name"))),
    }
}

fn layouts_asked(asked: &Value) -> Result<Vec<Layout>, CmdError> {
    let wrong = || {
        CmdError::bad_request(format!(
            "{LAYOUTS}: 1 to {MOST_LAYOUTS} different {{layout, variant?}}"
        ))
    };
    let layouts: Vec<Layout> = Deserialize::deserialize(asked).map_err(|_| wrong())?;
    let different = layouts
        .iter()
        .enumerate()
        .all(|(index, layout)| !layouts[..index].contains(layout));
    if layouts.is_empty() || layouts.len() > MOST_LAYOUTS || !different {
        return Err(wrong());
    }
    Ok(layouts)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::modules::input::keyboard::{CapsLockActs, SwitchKey};

    #[test]
    fn each_key_is_checked_and_written_as_its_kind() {
        let asked = Asked::from_args(&json!({
            "repeat_rate": 40, "sensitivity": 0.333, "tap_to_click": false, "caps": "ctrl"
        }))
        .unwrap();
        assert_eq!(
            asked.entries,
            [
                ("repeat_rate", Entry::Integer(40)),
                ("sensitivity", Entry::Number(0.33)),
                ("tap_to_click", Entry::Flag(false)),
            ]
        );
        assert_eq!(asked.sensitivity, Some(0.33));
        assert_eq!(asked.keyboard.caps, Some(CapsLockActs::Ctrl));
        let switch = Asked::from_args(&json!({"switch_with": "ctrl_shift"})).unwrap();
        assert_eq!(switch.keyboard.switch_with, Some(SwitchKey::CtrlShift));
        let copilot = Asked::from_args(&json!({"copilot_key": "super_shift"})).unwrap();
        assert_eq!(copilot.copilot_key, Some(CopilotChoice::SuperShift));
        assert!(copilot.entries.is_empty());
    }

    #[test]
    fn a_change_runs_again_only_the_part_its_keys_touch() {
        let parts = |args| Asked::from_args(&args).unwrap().parts();
        assert_eq!(parts(json!({"sensitivity": 0.2})), [Part::Feel]);
        assert_eq!(parts(json!({"tap_to_click": true})), [Part::Feel]);
        assert_eq!(parts(json!({"repeat_rate": 30})), [Part::Feel]);
        assert_eq!(parts(json!({"caps": "escape"})), [Part::Keymap]);
        assert_eq!(
            parts(json!({"copilot_key": "dictation"})),
            [Part::CopilotKey]
        );
        assert_eq!(
            parts(json!({"copilot_key": "right_ctrl", "repeat_rate": 30})),
            [Part::Feel, Part::CopilotKey]
        );
        assert_eq!(
            parts(json!({"layouts": [{"layout": "us"}], "repeat_delay": 300})),
            [Part::Keymap, Part::Feel]
        );
    }

    #[test]
    fn nothing_known_out_of_range_or_of_the_wrong_kind_is_a_bad_request() {
        for wrong in [
            json!({}),
            json!({"press": true}),
            json!({"repeat_rate": 5}),
            json!({"repeat_delay": 300.5}),
            json!({"sensitivity": 1.5}),
            json!({"scroll_speed": "fast"}),
            json!({"tap_to_click": 1}),
            json!({"caps": "shift"}),
            json!({"copilot_key": "left_ctrl"}),
            json!({"copilot_key": true}),
            json!({"layouts": []}),
            json!({"layouts": [{"layout": "us"}, {"layout": "us"}]}),
            json!({"layouts": [{"layout": "us"}, {"layout": "de"}, {"layout": "fr"},
                                {"layout": "it"}, {"layout": "es"}]}),
            json!({"layouts": [{"variant": "intl"}]}),
        ] {
            assert_eq!(
                Asked::from_args(&wrong).unwrap_err().code,
                "bad_request",
                "{wrong}"
            );
        }
    }
}
