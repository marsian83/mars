use serde::Deserialize;
use serde::Serialize;

use crate::answer::CopilotDefault;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerValues {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<KeyboardValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<UserValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi_ssid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copilot: Option<CopilotChoice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secure_boot_after_first_start: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopilotChoice {
    Skipped,
    Dictation,
    RightCtrl,
}

impl From<Option<CopilotDefault>> for CopilotChoice {
    fn from(default: Option<CopilotDefault>) -> Self {
        match default {
            None => Self::Skipped,
            Some(CopilotDefault::Dictation) => Self::Dictation,
            Some(CopilotDefault::RightCtrl) => Self::RightCtrl,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardValue {
    pub layout: String,
    #[serde(default)]
    pub variant: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserValue {
    pub name: String,
    #[serde(default)]
    pub full_name: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_recorded_is_an_empty_object() {
        let wire = serde_json::to_value(AnswerValues::default()).unwrap();
        assert_eq!(wire, serde_json::json!({}));
        let from_nulls: AnswerValues =
            serde_json::from_value(serde_json::json!({"hostname": null, "copilot": null})).unwrap();
        assert_eq!(from_nulls, AnswerValues::default());
    }

    #[test]
    fn recorded_values_carry_no_secret() {
        let values = AnswerValues {
            keyboard: Some(KeyboardValue {
                layout: "de".to_owned(),
                variant: "nodeadkeys".to_owned(),
            }),
            user: Some(UserValue {
                name: "alice".to_owned(),
                full_name: "Alice Example".to_owned(),
            }),
            wifi_ssid: Some("Home".to_owned()),
            copilot: Some(CopilotChoice::Skipped),
            ..AnswerValues::default()
        };
        let wire = serde_json::to_value(&values).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({
                "keyboard": {"layout": "de", "variant": "nodeadkeys"},
                "user": {"name": "alice", "full_name": "Alice Example"},
                "wifi_ssid": "Home",
                "copilot": "skipped"
            })
        );
        assert_eq!(
            serde_json::from_value::<AnswerValues>(wire).unwrap(),
            values
        );
    }

    #[test]
    fn the_copilot_value_names_what_the_key_does() {
        let cases = [
            (None, "skipped"),
            (Some(CopilotDefault::Dictation), "dictation"),
            (Some(CopilotDefault::RightCtrl), "right_ctrl"),
        ];
        for (default, wire) in cases {
            let choice = CopilotChoice::from(default);
            assert_eq!(
                serde_json::to_value(choice).unwrap(),
                serde_json::json!(wire)
            );
        }
    }
}
