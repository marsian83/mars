use std::collections::BTreeMap;

use super::flag::Flag;
use super::picture::Picture;
use super::snapshot::CameraKind;
use crate::modules::theme::settings_file::{
    CAMERA_FPS, CAMERA_PRESET, CAMERA_VALUES, CameraChoice, Entry,
};

const FORGOTTEN_PRESET: &str = "";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Choice {
    pub preset: Option<String>,
    pub picture: Picture,
    pub flags: BTreeMap<Flag, bool>,
}

impl Choice {
    #[must_use]
    pub(super) fn from_setting(choice: &CameraChoice) -> Choice {
        Choice {
            preset: choice.preset.clone(),
            picture: Picture::from_numbers(&choice.values, choice.fps),
            flags: Flag::ALL
                .into_iter()
                .filter_map(|flag| Some((flag, *choice.flags.get(flag.key())?)))
                .collect(),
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
    pub(super) fn flag(&self, flag: Flag, kind: CameraKind) -> bool {
        self.flags
            .get(&flag)
            .copied()
            .unwrap_or_else(|| flag.unchosen(kind))
    }

    #[must_use]
    fn stored(&self, flag: Flag) -> Option<bool> {
        self.flags.get(&flag).copied().or(flag.cores_default())
    }

    #[must_use]
    pub(super) fn entry(&self) -> Entry {
        let preset = self.preset.clone().map_or(Entry::Absent, Entry::Text);
        let mut table = vec![
            (CAMERA_PRESET.to_string(), preset),
            (CAMERA_FPS.to_string(), Entry::Integer(self.picture.fps)),
            (
                CAMERA_VALUES.to_string(),
                Entry::Integers(self.picture.values()),
            ),
        ];
        table.extend(Flag::ALL.into_iter().map(|flag| {
            (
                flag.key().to_string(),
                self.stored(flag).map_or(Entry::Absent, Entry::Flag),
            )
        }));
        Entry::Table(table)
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
        fields.extend(Flag::ALL.into_iter().filter_map(|flag| {
            let on = self.stored(flag)?;
            Some(format!("{}={}", flag.key(), i64::from(on)))
        }));
        fields.join("\t")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(chosen: &[(&str, bool)]) -> BTreeMap<String, bool> {
        chosen
            .iter()
            .map(|(key, on)| ((*key).to_string(), *on))
            .collect()
    }

    #[test]
    fn the_request_carries_every_value_then_mirror_effects_and_framing_when_chosen() {
        let choice = Choice::from_setting(&CameraChoice {
            fps: Some(15),
            values: BTreeMap::from([("warmth".into(), 30)]),
            flags: flags(&[("framing", true), ("mirror", true), ("effects", false)]),
            ..CameraChoice::default()
        });
        assert_eq!(
            choice.set_request("usb:046d:0825:A1"),
            "set\tusb:046d:0825:A1\texposure=0\tshadows=0\twarmth=30\tsaturation=100\t\
             contrast=100\tbrightness=0\tskin=0\tdenoise=0\tsharpness=0\tfps=15\tmirror=1\teffects=0\t\
             framing=1"
        );
        let unchosen = Choice::default().set_request("acpi:OVTI02E1:00");
        assert!(unchosen.ends_with("\tfps=30\tmirror=0"), "{unchosen}");
    }

    #[test]
    fn an_unchosen_flag_reads_as_the_services_default_for_the_kind() {
        let choice = Choice::from_setting(&CameraChoice {
            flags: flags(&[("framing", false)]),
            ..CameraChoice::default()
        });
        assert!(choice.flag(Flag::Effects, CameraKind::Builtin));
        assert!(choice.flag(Flag::Effects, CameraKind::Link));
        assert!(!choice.flag(Flag::Effects, CameraKind::Usb));
        assert!(!choice.flag(Flag::Framing, CameraKind::Builtin));
        assert!(!choice.flag(Flag::Mirror, CameraKind::Builtin));
        let unchosen = Choice::default();
        assert!(unchosen.flag(Flag::Framing, CameraKind::Builtin));
        assert!(!unchosen.flag(Flag::Framing, CameraKind::Link));
        assert!(!unchosen.flag(Flag::Framing, CameraKind::Usb));
        assert!(!choice.flag(Flag::Mirror, CameraKind::Usb));
    }
}
