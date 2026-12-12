use serde::Serialize;

use super::entries::Access;
use super::entries::Owner;
use super::entries::TargetEntry;

pub const ZSHRC: &str = ".zshrc";
pub(super) const FILE_MODE: u32 = 0o644;
pub(super) const FOLDER_MODE: u32 = 0o755;
pub(super) const STATE: &str = ".local/state";
const WELCOME_STAGE: &str = "{\"stage\":\"first\"}\n";
const WELCOME_STAGE_WITHOUT_SECURE_BOOT: &str =
    "{\"stage\":\"first\",\"hidden\":[\"secureboot\"]}\n";
const FEATURES_TABLE: &str = "[features]\noff = [\"dictation\"]\n";
const DEVICE_NAME_BREAKERS: [char; 2] = ['"', '\\'];
const COPILOT_RECORD_VERSION: u32 = 1;
const MOST_KEYS_IN_A_PRESS: usize = 8;
const HIGHEST_KEY_CODE: u16 = 767;
const MODIFIER_CODES: [u16; 8] = [29, 42, 54, 56, 97, 100, 125, 126];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeChoice {
    pub scheme: String,
    pub accent: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CopilotDefault {
    Dictation,
    RightCtrl,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CopilotKey {
    pub device: String,
    pub press: Vec<u16>,
    pub holds: bool,
    pub burst_ms: u32,
    pub default: CopilotDefault,
}

#[derive(Serialize)]
struct CopilotRecord<'key> {
    version: u32,
    #[serde(flatten)]
    key: &'key CopilotKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstLogin<'answers> {
    pub home: &'answers str,
    pub owner: Owner,
    pub zshrc: Option<&'answers [u8]>,
    pub theme: Option<&'answers ThemeChoice>,
    pub copilot_key: Option<&'answers CopilotKey>,
    pub secure_boot_after_first_start: bool,
}

impl ThemeChoice {
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        is_plain_name(&self.scheme) && self.accent.as_deref().is_none_or(is_plain_name)
    }

    fn theme_table(&self) -> String {
        let accent = self
            .accent
            .as_ref()
            .map(|accent| format!("accent = \"{accent}\"\n"))
            .unwrap_or_default();
        format!("[theme]\nscheme = \"{}\"\n{accent}\n", self.scheme)
    }
}

#[must_use]
pub fn settings_toml(theme: Option<&ThemeChoice>) -> String {
    let theme = theme.map(ThemeChoice::theme_table).unwrap_or_default();
    format!("{theme}{FEATURES_TABLE}")
}

impl CopilotKey {
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        let Some((trigger, held_first)) = self.press.split_last() else {
            return false;
        };
        self.press.len() <= MOST_KEYS_IN_A_PRESS
            && self
                .press
                .iter()
                .all(|code| (1..=HIGHEST_KEY_CODE).contains(code))
            && !MODIFIER_CODES.contains(trigger)
            && held_first.iter().all(|code| MODIFIER_CODES.contains(code))
            && !self.device.is_empty()
            && !self.device.chars().any(|character| {
                character.is_control() || DEVICE_NAME_BREAKERS.contains(&character)
            })
    }

    #[must_use]
    pub fn record_json(&self) -> String {
        let record = CopilotRecord {
            version: COPILOT_RECORD_VERSION,
            key: self,
        };
        let mut json = serde_json::to_string(&record).expect("a Copilot record always serializes");
        json.push('\n');
        json
    }
}

impl FirstLogin<'_> {
    #[must_use]
    pub fn entries(&self) -> Vec<TargetEntry> {
        let access = Access::Exact {
            mode: FILE_MODE,
            owner: self.owner,
        };
        let folder = Access::Exact {
            mode: FOLDER_MODE,
            owner: self.owner,
        };
        let config = format!("{}/.config/mars", self.home);
        let state = format!("{}/{STATE}/mars", self.home);
        let mut entries = vec![
            TargetEntry::Directory {
                path: config.clone(),
                access: folder,
            },
            TargetEntry::Directory {
                path: state.clone(),
                access: folder,
            },
            TargetEntry::File {
                path: format!("{config}/settings.toml"),
                contents: settings_toml(self.theme).into_bytes(),
                access,
            },
            TargetEntry::File {
                path: format!("{state}/welcome.json"),
                contents: self.welcome_stage().as_bytes().to_vec(),
                access,
            },
        ];
        if let Some(zshrc) = self.zshrc {
            entries.push(TargetEntry::File {
                path: format!("{}/{ZSHRC}", self.home),
                contents: zshrc.to_vec(),
                access,
            });
        }
        let copilot_path = format!("{state}/copilot-key.json");
        entries.push(match self.copilot_key {
            Some(key) => TargetEntry::File {
                path: copilot_path,
                contents: key.record_json().into_bytes(),
                access,
            },
            None => TargetEntry::Absent { path: copilot_path },
        });
        entries
    }

    fn welcome_stage(&self) -> &'static str {
        if self.secure_boot_after_first_start {
            WELCOME_STAGE
        } else {
            WELCOME_STAGE_WITHOUT_SECURE_BOOT
        }
    }
}

fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "_-".contains(character))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copilot_record_has_the_shape_the_welcome_reads() {
        let key = CopilotKey {
            device: "at-translated-set-2-keyboard".to_owned(),
            press: vec![125, 42, 110],
            holds: false,
            burst_ms: 3,
            default: CopilotDefault::RightCtrl,
        };
        assert!(key.is_well_formed());
        assert_eq!(
            key.record_json(),
            "{\"version\":1,\"device\":\"at-translated-set-2-keyboard\",\"press\":[125,42,110],\"holds\":false,\"burst_ms\":3,\"default\":\"right_ctrl\"}\n"
        );
    }

    #[test]
    fn a_copilot_press_must_end_on_its_one_trigger() {
        let mut key = CopilotKey {
            device: "keyboard".to_owned(),
            press: vec![125, 42],
            holds: true,
            burst_ms: 0,
            default: CopilotDefault::Dictation,
        };
        assert!(!key.is_well_formed());
        key.press = vec![110, 125, 42, 110];
        assert!(!key.is_well_formed());
        key.press = vec![768];
        assert!(!key.is_well_formed());
        key.press = vec![125; 9];
        assert!(!key.is_well_formed());
        key.press = Vec::new();
        assert!(!key.is_well_formed());
    }

    #[test]
    fn a_device_name_the_reader_can_not_take_is_refused() {
        let key = CopilotKey {
            device: "keyboard \"two\"".to_owned(),
            press: vec![125, 42, 110],
            holds: true,
            burst_ms: 2,
            default: CopilotDefault::Dictation,
        };
        assert!(!key.is_well_formed());
    }

    #[test]
    fn settings_start_with_dictation_off_as_setup_sh_writes_them() {
        assert_eq!(settings_toml(None), "[features]\noff = [\"dictation\"]\n");
        let theme = ThemeChoice {
            scheme: "nord".to_owned(),
            accent: None,
        };
        assert_eq!(
            settings_toml(Some(&theme)),
            "[theme]\nscheme = \"nord\"\n\n[features]\noff = [\"dictation\"]\n"
        );
    }

    #[test]
    fn theme_names_can_not_break_out_of_their_quotes() {
        let theme = ThemeChoice {
            scheme: "nord\"\n[features]".to_owned(),
            accent: None,
        };
        assert!(!theme.is_well_formed());
    }
}
