use super::picture::{MIRROR_KEY, Picture};
use crate::modules::theme::settings_file::{
    CAMERA_EFFECTS, CAMERA_FPS, CAMERA_MIRROR, CAMERA_PRESET, CAMERA_VALUES, CameraChoice, Entry,
};

const EFFECTS_KEY: &str = "effects";
const FORGOTTEN_PRESET: &str = "";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Choice {
    pub preset: Option<String>,
    pub picture: Picture,
    pub mirror: bool,
    pub effects: Option<bool>,
}

impl Choice {
    #[must_use]
    pub(super) fn from_setting(choice: &CameraChoice) -> Choice {
        Choice {
            preset: choice.preset.clone(),
            picture: Picture::from_numbers(&choice.values, choice.fps),
            mirror: choice.mirror.unwrap_or(false),
            effects: choice.effects,
        }
    }

    #[must_use]
    pub(super) fn with_preset_forgotten(self) -> Choice {
        Choice {
            preset: Some(FORGOTTEN_PRESET.to_string()),
            ..self
        }
    }

    #[must_use]
    pub(super) fn entry(&self) -> Entry {
        let preset = self.preset.clone().map_or(Entry::Absent, Entry::Text);
        let effects = self.effects.map_or(Entry::Absent, Entry::Flag);
        Entry::Table(vec![
            (CAMERA_PRESET.to_string(), preset),
            (CAMERA_FPS.to_string(), Entry::Integer(self.picture.fps)),
            (
                CAMERA_VALUES.to_string(),
                Entry::Integers(self.picture.values()),
            ),
            (CAMERA_MIRROR.to_string(), Entry::Flag(self.mirror)),
            (CAMERA_EFFECTS.to_string(), effects),
        ])
    }

    #[must_use]
    pub(super) fn set_request(&self, camera: &str) -> String {
        let mut fields = vec!["set".to_string(), camera.to_string()];
        fields.extend(
            self.picture
                .values_with_fps()
                .into_iter()
                .map(|(key, value)| format!("{key}={value}")),
        );
        fields.push(format!("{MIRROR_KEY}={}", i64::from(self.mirror)));
        if let Some(effects) = self.effects {
            fields.push(format!("{EFFECTS_KEY}={}", i64::from(effects)));
        }
        fields.join("\t")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn the_request_carries_every_value_then_mirror_and_effects_when_chosen() {
        let choice = Choice::from_setting(&CameraChoice {
            fps: Some(15),
            values: BTreeMap::from([("warmth".into(), 30)]),
            mirror: Some(true),
            effects: Some(false),
            ..CameraChoice::default()
        });
        assert_eq!(
            choice.set_request("usb:046d:0825:A1"),
            "set\tusb:046d:0825:A1\texposure=0\tshadows=0\twarmth=30\tsaturation=100\t\
             contrast=100\tbrightness=0\tskin=0\tdenoise=0\tsharpness=0\tfps=15\tmirror=1\teffects=0"
        );
        let unchosen = Choice::default().set_request("acpi:OVTI02E1:00");
        assert!(unchosen.ends_with("\tfps=30\tmirror=0"), "{unchosen}");
    }
}
