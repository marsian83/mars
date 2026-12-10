use serde::Deserialize;
use serde::Serialize;

use crate::secret::Secret;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Answer {
    Keyboard {
        layout: String,
        #[serde(default)]
        variant: String,
        keymap: String,
    },
    Language {
        locale: String,
    },
    Timezone {
        zone: String,
    },
    Hostname {
        name: String,
    },
    User {
        name: String,
        #[serde(default)]
        full_name: String,
        password: Secret,
    },
    DiskPassphrase {
        value: Secret,
        repeat: Secret,
        #[serde(default)]
        accept_weak: bool,
        #[serde(default)]
        accept_untypable: bool,
    },
    DiskPassphraseSameAsLogin {
        #[serde(default)]
        accept_weak: bool,
    },
    Theme {
        name: String,
    },
    Wifi {
        copy_profile: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ssid: Option<String>,
    },
    SecureBootAfterFirstStart {
        enroll: bool,
    },
    CopilotKey {
        key: Option<CopilotKey>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnswerKind {
    Keyboard,
    Language,
    Timezone,
    Hostname,
    User,
    DiskPassphrase,
    Theme,
    Wifi,
    SecureBootAfterFirstStart,
    CopilotKey,
}

impl Answer {
    #[must_use]
    pub fn kind(&self) -> AnswerKind {
        match self {
            Self::Keyboard { .. } => AnswerKind::Keyboard,
            Self::Language { .. } => AnswerKind::Language,
            Self::Timezone { .. } => AnswerKind::Timezone,
            Self::Hostname { .. } => AnswerKind::Hostname,
            Self::User { .. } => AnswerKind::User,
            Self::DiskPassphrase { .. } | Self::DiskPassphraseSameAsLogin { .. } => {
                AnswerKind::DiskPassphrase
            }
            Self::Theme { .. } => AnswerKind::Theme,
            Self::Wifi { .. } => AnswerKind::Wifi,
            Self::SecureBootAfterFirstStart { .. } => AnswerKind::SecureBootAfterFirstStart,
            Self::CopilotKey { .. } => AnswerKind::CopilotKey,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopilotKey {
    pub version: u32,
    pub device: String,
    pub press: Vec<u16>,
    pub holds: bool,
    pub burst_ms: u32,
    pub default: CopilotDefault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopilotDefault {
    Dictation,
    RightCtrl,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copilot_key_answer_carries_the_first_login_record_as_written() {
        let line = r#"{"kind":"copilot_key","key":{"version":1,"device":"at-translated-set-2-keyboard","press":[125,42,194],"holds":true,"burst_ms":3,"default":"dictation"}}"#;
        let answer: Answer = serde_json::from_str(line).unwrap();
        let Answer::CopilotKey { key: Some(key) } = &answer else {
            panic!("a copilot key answer")
        };
        assert_eq!(key.press, [125, 42, 194]);
        assert_eq!(key.default, CopilotDefault::Dictation);
        let back = serde_json::to_value(&answer).unwrap();
        assert_eq!(
            back,
            serde_json::from_str::<serde_json::Value>(line).unwrap()
        );
    }

    #[test]
    fn a_skipped_copilot_key_is_a_null_key() {
        let answer: Answer = serde_json::from_str(r#"{"kind":"copilot_key","key":null}"#).unwrap();
        assert!(answer == Answer::CopilotKey { key: None });
    }

    #[test]
    fn the_login_password_as_passphrase_starts_with_the_weak_tick_off() {
        let line = r#"{"kind":"disk_passphrase_same_as_login"}"#;
        let answer: Answer = serde_json::from_str(line).unwrap();
        assert!(answer == Answer::DiskPassphraseSameAsLogin { accept_weak: false });
        assert_eq!(answer.kind(), AnswerKind::DiskPassphrase);
        let ticked = r#"{"kind":"disk_passphrase_same_as_login","accept_weak":true}"#;
        let answer: Answer = serde_json::from_str(ticked).unwrap();
        assert!(answer == Answer::DiskPassphraseSameAsLogin { accept_weak: true });
        assert_eq!(serde_json::to_string(&answer).unwrap(), ticked);
    }

    #[test]
    fn a_wifi_answer_names_the_network_it_copies() {
        let line = r#"{"kind":"wifi","copy_profile":true,"ssid":"Home"}"#;
        let answer: Answer = serde_json::from_str(line).unwrap();
        assert!(
            answer
                == Answer::Wifi {
                    copy_profile: true,
                    ssid: Some("Home".to_owned())
                }
        );
        assert_eq!(serde_json::to_string(&answer).unwrap(), line);
        let without: Answer =
            serde_json::from_str(r#"{"kind":"wifi","copy_profile":false}"#).unwrap();
        assert!(
            without
                == Answer::Wifi {
                    copy_profile: false,
                    ssid: None
                }
        );
    }

    #[test]
    fn a_passphrase_answer_starts_with_both_ticks_off() {
        let line = r#"{"kind":"disk_passphrase","value":"a b","repeat":"a b"}"#;
        let Answer::DiskPassphrase {
            accept_weak,
            accept_untypable,
            ..
        } = serde_json::from_str::<Answer>(line).unwrap()
        else {
            panic!("a passphrase answer")
        };
        assert!(!accept_weak && !accept_untypable);
    }
}
