use std::io;
use std::ops::Range;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use tokio::fs;

use super::asked::COPILOT_KEY;
use crate::mailbox::CmdError;
use crate::modules::theme::settings_file::Entry;
use crate::util::atomic_file::{Link, write_atomically};
use crate::util::xdg;

const RECORD: &str = "mars/copilot-key.json";
const VERSION_ONE: Range<f64> = 1.0..2.0;
const MOST_KEYS: usize = 8;
const HIGHEST_CODE: u16 = 767;
const MODIFIER_CODES: [u16; 8] = [29, 97, 42, 54, 56, 100, 125, 126];
const UNSAFE_IN_NAME: [char; 2] = ['"', '\\'];

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CopilotKey {
    version: Number,
    device: String,
    press: Vec<u16>,
    holds: bool,
    #[serde(default)]
    default: Value,
}

impl CopilotKey {
    pub async fn recorded() -> Option<CopilotKey> {
        let text = fs::read_to_string(xdg::state().join(RECORD)).await.ok()?;
        CopilotKey::parsed(&text)
    }

    pub(super) fn record(text: &str) -> io::Result<()> {
        write_atomically(
            &xdg::state().join(RECORD),
            text.as_bytes(),
            Link::WriteTarget,
        )
    }

    #[must_use]
    pub fn parsed(text: &str) -> Option<CopilotKey> {
        let key: CopilotKey = serde_json::from_str(text).ok()?;
        key.is_whole().then_some(key)
    }

    fn is_whole(&self) -> bool {
        let Some((trigger, held)) = self.press.split_last() else {
            return false;
        };
        let codes_known = self
            .press
            .iter()
            .all(|code| (1..=HIGHEST_CODE).contains(code));
        self.version
            .as_f64()
            .is_some_and(|version| VERSION_ONE.contains(&version))
            && !self.device.is_empty()
            && !self.device.contains(UNSAFE_IN_NAME)
            && self.press.len() <= MOST_KEYS
            && codes_known
            && held.iter().all(|code| MODIFIER_CODES.contains(code))
            && !MODIFIER_CODES.contains(trigger)
    }

    fn default_choice(&self) -> CopilotChoice {
        match self.default.as_str() {
            Some("right_ctrl") => CopilotChoice::RightCtrl,
            _ => CopilotChoice::Dictation,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CopilotWatch {
    Listening,
    TooSlow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum CopilotChoice {
    Dictation,
    RightCtrl,
    Super,
    SuperShift,
}

impl CopilotChoice {
    const ALL: [CopilotChoice; 4] = [
        CopilotChoice::Dictation,
        CopilotChoice::RightCtrl,
        CopilotChoice::Super,
        CopilotChoice::SuperShift,
    ];

    #[must_use]
    pub(super) fn key(self) -> &'static str {
        match self {
            CopilotChoice::Dictation => "dictation",
            CopilotChoice::RightCtrl => "right_ctrl",
            CopilotChoice::Super => "super",
            CopilotChoice::SuperShift => "super_shift",
        }
    }

    pub(super) fn written_for(self, recorded: Option<&CopilotKey>) -> Result<Entry, CmdError> {
        let Some(key) = recorded else {
            return Err(CmdError::bad_request(format!(
                "{COPILOT_KEY}: this machine has no Copilot key record"
            )));
        };
        if self == key.default_choice() {
            return Ok(Entry::Absent);
        }
        Ok(Entry::Text(self.key().to_string()))
    }
}

impl FromStr for CopilotChoice {
    type Err = CmdError;

    fn from_str(key: &str) -> Result<CopilotChoice, CmdError> {
        CopilotChoice::ALL
            .into_iter()
            .find(|choice| choice.key() == key)
            .ok_or_else(|| {
                let keys: Vec<&str> = CopilotChoice::ALL
                    .into_iter()
                    .map(CopilotChoice::key)
                    .collect();
                CmdError::bad_request(format!("{COPILOT_KEY}: one of {}", keys.join(", ")))
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(super) struct CopilotKeyUse {
    choice: CopilotChoice,
    wanted: CopilotChoice,
    default: CopilotChoice,
    holds: bool,
    installed: bool,
    rewrites: bool,
}

impl CopilotKeyUse {
    #[must_use]
    pub(super) fn of(hyprland_says: &str) -> Option<CopilotKeyUse> {
        let words: Vec<&str> = hyprland_says.split_whitespace().collect();
        let [choice, wanted, default, holds, installed, rewrites] = words.as_slice() else {
            return None;
        };
        Some(CopilotKeyUse {
            choice: choice.parse().ok()?,
            wanted: wanted.parse().ok()?,
            default: default.parse().ok()?,
            holds: holds.parse().ok()?,
            installed: installed.parse().ok()?,
            rewrites: rewrites.parse().ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORDED: &str = r#"{"version":1,"device":"at-translated-set-2-keyboard","press":[125,42,193],"holds":true,"burst_ms":3}"#;

    fn with(fields: &str) -> String {
        format!(r#"{{"device":"kbd","holds":false,{fields}}}"#)
    }

    fn with_press(press: &str) -> String {
        with(&format!(r#""version":1,"press":{press}"#))
    }

    fn default_of(fields: &str) -> Option<CopilotChoice> {
        CopilotKey::parsed(&with(fields)).map(|key| key.default_choice())
    }

    #[test]
    fn a_whole_record_parses_and_its_default_is_dictation_unless_it_says_right_ctrl() {
        let key = CopilotKey::parsed(RECORDED).expect("a whole record");
        assert_eq!(key.default_choice(), CopilotChoice::Dictation);
        let press = r#""version":1,"press":[125,42,193]"#;
        assert_eq!(
            default_of(&format!(r#"{press},"default":"right_ctrl""#)),
            Some(CopilotChoice::RightCtrl)
        );
        for unknown in [r#""off""#, "5", "null", r#""super_shift""#] {
            assert_eq!(
                default_of(&format!(r#"{press},"default":{unknown}"#)),
                Some(CopilotChoice::Dictation),
                "{unknown}"
            );
        }
    }

    #[test]
    fn version_1_may_be_written_as_any_number_lua_reads_as_1() {
        for version in ["1", "1.0", "1.5"] {
            let record = with(&format!(r#""version":{version},"press":[193]"#));
            assert!(CopilotKey::parsed(&record).is_some(), "{version}");
        }
    }

    #[test]
    fn a_record_that_doesnt_parse_or_isnt_version_1_is_no_record() {
        for broken in [
            String::new(),
            "{".to_string(),
            with(r#""version":2,"press":[193]"#),
            with(r#""version":"1","press":[193]"#),
            with(r#""press":[193]"#),
            r#"{"version":1,"device":"","press":[193],"holds":true}"#.to_string(),
            r#"{"version":1,"device":"a\"b","press":[193],"holds":true}"#.to_string(),
            r#"{"version":1,"device":"kbd","press":[193]}"#.to_string(),
            r#"{"version":1,"device":"kbd","press":[193],"holds":"yes"}"#.to_string(),
        ] {
            assert_eq!(CopilotKey::parsed(&broken), None, "{broken}");
        }
    }

    #[test]
    fn the_sequence_is_modifiers_then_one_trigger() {
        for wrong in [
            "[]",
            "[125,42]",
            "[30,42,193]",
            "[125,42,193,194]",
            "[0]",
            "[768]",
            "[125,125,125,125,125,125,125,125,193]",
        ] {
            assert_eq!(CopilotKey::parsed(&with_press(wrong)), None, "{wrong}");
        }
        assert!(CopilotKey::parsed(&with_press("[29,125,42,56,193]")).is_some());
    }

    #[test]
    fn hyprland_says_what_the_key_does_now_what_is_asked_and_the_default() {
        let now = CopilotKeyUse::of("dictation super_shift right_ctrl true false false");
        assert_eq!(
            serde_json::to_value(now).unwrap(),
            serde_json::json!({
                "choice": "dictation",
                "wanted": "super_shift",
                "default": "right_ctrl",
                "holds": true,
                "installed": false,
                "rewrites": false,
            })
        );
    }

    #[test]
    fn no_key_in_hyprland_or_an_error_answer_is_nothing() {
        for answer in [
            "none",
            "",
            "error: [string \"...\"]:1: attempt to index a nil value",
            "dictation dictation dictation true true",
            "ctrl dictation dictation true true false",
            "dictation dictation dictation yes true false",
        ] {
            assert_eq!(CopilotKeyUse::of(answer), None, "{answer}");
        }
    }

    #[test]
    fn the_machines_default_is_written_as_no_choice_and_only_with_a_record() {
        let key = CopilotKey::parsed(RECORDED).expect("a whole record");
        assert_eq!(
            CopilotChoice::RightCtrl.written_for(Some(&key)).unwrap(),
            Entry::Text("right_ctrl".into())
        );
        assert_eq!(
            CopilotChoice::Dictation.written_for(Some(&key)).unwrap(),
            Entry::Absent
        );
        assert_eq!(
            CopilotChoice::Dictation.written_for(None).unwrap_err().code,
            "bad_request"
        );
    }

    #[test]
    fn a_choice_is_one_of_four_names() {
        for name in ["dictation", "right_ctrl", "super", "super_shift"] {
            assert_eq!(name.parse::<CopilotChoice>().unwrap().key(), name);
        }
        assert_eq!(
            "ctrl".parse::<CopilotChoice>().unwrap_err().code,
            "bad_request"
        );
    }
}
