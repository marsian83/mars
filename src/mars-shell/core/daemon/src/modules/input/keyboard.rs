use std::str::FromStr;

use serde::Deserialize;

use crate::mailbox::CmdError;

pub(super) const MOST_LAYOUTS: usize = 4;
const LIST_SEPARATOR: &str = ",";
const GROUP_PREFIX: &str = "grp:";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(super) struct Layout {
    pub layout: String,
    #[serde(default)]
    pub variant: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SwitchKey {
    AltSpace,
    AltShift,
    CtrlShift,
    CapsLock,
}

impl SwitchKey {
    const ALL: [SwitchKey; 4] = [
        SwitchKey::AltSpace,
        SwitchKey::AltShift,
        SwitchKey::CtrlShift,
        SwitchKey::CapsLock,
    ];
    const FIRST_PICK: SwitchKey = SwitchKey::AltSpace;

    #[must_use]
    pub(super) fn key(self) -> &'static str {
        match self {
            SwitchKey::AltSpace => "alt_space",
            SwitchKey::AltShift => "alt_shift",
            SwitchKey::CtrlShift => "ctrl_shift",
            SwitchKey::CapsLock => "caps",
        }
    }

    fn option(self) -> &'static str {
        match self {
            SwitchKey::AltSpace => "grp:alt_space_toggle",
            SwitchKey::AltShift => "grp:alt_shift_toggle",
            SwitchKey::CtrlShift => "grp:ctrl_shift_toggle",
            SwitchKey::CapsLock => "grp:caps_toggle",
        }
    }

    fn combos(self) -> &'static [&'static str] {
        match self {
            SwitchKey::AltSpace => &["ALT+space"],
            SwitchKey::AltShift => &["ALT+shift_l", "ALT+shift_r", "SHIFT+alt_l", "SHIFT+alt_r"],
            SwitchKey::CtrlShift => &[
                "CTRL+shift_l",
                "CTRL+shift_r",
                "SHIFT+control_l",
                "SHIFT+control_r",
            ],
            SwitchKey::CapsLock => &[],
        }
    }
}

#[must_use]
pub fn layout_switch_combos(kb_options: &str) -> &'static [&'static str] {
    Keyboard::of("", "", kb_options)
        .switch_with()
        .map_or(&[], SwitchKey::combos)
}

impl FromStr for SwitchKey {
    type Err = CmdError;

    fn from_str(key: &str) -> Result<SwitchKey, CmdError> {
        SwitchKey::ALL
            .into_iter()
            .find(|switch| switch.key() == key)
            .ok_or_else(|| {
                let keys: Vec<&str> = SwitchKey::ALL.into_iter().map(SwitchKey::key).collect();
                CmdError::bad_request(format!("switch_with: one of {}", keys.join(", ")))
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CapsLockActs {
    CapsLock,
    Ctrl,
    Escape,
    Off,
}

impl CapsLockActs {
    const ALL: [CapsLockActs; 4] = [
        CapsLockActs::CapsLock,
        CapsLockActs::Ctrl,
        CapsLockActs::Escape,
        CapsLockActs::Off,
    ];

    #[must_use]
    pub(super) fn key(self) -> &'static str {
        match self {
            CapsLockActs::CapsLock => "caps",
            CapsLockActs::Ctrl => "ctrl",
            CapsLockActs::Escape => "escape",
            CapsLockActs::Off => "off",
        }
    }

    fn option(self) -> Option<&'static str> {
        match self {
            CapsLockActs::CapsLock => None,
            CapsLockActs::Ctrl => Some("ctrl:nocaps"),
            CapsLockActs::Escape => Some("caps:escape"),
            CapsLockActs::Off => Some("caps:none"),
        }
    }

    fn is_one_of_their_options(option: &str) -> bool {
        CapsLockActs::ALL
            .into_iter()
            .any(|acts| acts.option() == Some(option))
    }
}

impl FromStr for CapsLockActs {
    type Err = CmdError;

    fn from_str(key: &str) -> Result<CapsLockActs, CmdError> {
        CapsLockActs::ALL
            .into_iter()
            .find(|acts| acts.key() == key)
            .ok_or_else(|| {
                let keys: Vec<&str> = CapsLockActs::ALL
                    .into_iter()
                    .map(CapsLockActs::key)
                    .collect();
                CmdError::bad_request(format!("caps: one of {}", keys.join(", ")))
            })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct KeyboardAsk {
    pub layouts: Option<Vec<Layout>>,
    pub switch_with: Option<SwitchKey>,
    pub caps: Option<CapsLockActs>,
}

impl KeyboardAsk {
    #[must_use]
    pub(super) fn is_empty(&self) -> bool {
        self.layouts.is_none() && self.switch_with.is_none() && self.caps.is_none()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Keyboard {
    pub layouts: Vec<Layout>,
    pub options: Vec<String>,
}

impl Keyboard {
    #[must_use]
    pub(super) fn of(kb_layout: &str, kb_variant: &str, kb_options: &str) -> Keyboard {
        let variants: Vec<&str> = kb_variant.split(LIST_SEPARATOR).map(str::trim).collect();
        let layouts = kb_layout
            .split(LIST_SEPARATOR)
            .map(str::trim)
            .enumerate()
            .filter(|(_, layout)| !layout.is_empty())
            .map(|(index, layout)| Layout {
                layout: layout.to_string(),
                variant: variants.get(index).copied().unwrap_or_default().to_string(),
            })
            .collect();
        let options = kb_options
            .split(LIST_SEPARATOR)
            .map(str::trim)
            .filter(|option| !option.is_empty())
            .map(str::to_string)
            .collect();
        Keyboard { layouts, options }
    }

    #[must_use]
    pub(super) fn switch_with(&self) -> Option<SwitchKey> {
        SwitchKey::ALL
            .into_iter()
            .find(|switch| self.options.iter().any(|option| option == switch.option()))
    }

    #[must_use]
    pub(super) fn caps(&self) -> CapsLockActs {
        CapsLockActs::ALL
            .into_iter()
            .find(|acts| {
                acts.option()
                    .is_some_and(|wanted| self.options.iter().any(|option| option == wanted))
            })
            .unwrap_or(CapsLockActs::CapsLock)
    }

    #[must_use]
    pub(super) fn after(&self, ask: &KeyboardAsk) -> Keyboard {
        let layouts = ask.layouts.clone().unwrap_or_else(|| self.layouts.clone());
        let several = layouts.len() > 1;
        let has_switch = self
            .options
            .iter()
            .any(|option| option.starts_with(GROUP_PREFIX));
        let switch = ask
            .switch_with
            .or_else(|| (!has_switch).then_some(SwitchKey::FIRST_PICK))
            .filter(|_| several);
        let keeps_switch = several && switch.is_none();
        let in_effect = switch.or_else(|| self.switch_with().filter(|_| keeps_switch));
        let switch_on_caps = in_effect == Some(SwitchKey::CapsLock);
        let caps_replaced = ask.caps.is_some() || switch_on_caps;
        let mut options: Vec<String> = self
            .options
            .iter()
            .filter(|option| keeps_switch || !option.starts_with(GROUP_PREFIX))
            .filter(|option| !caps_replaced || !CapsLockActs::is_one_of_their_options(option))
            .cloned()
            .collect();
        options.extend(switch.map(|key| key.option().to_string()));
        if !switch_on_caps {
            options.extend(ask.caps.and_then(CapsLockActs::option).map(str::to_string));
        }
        Keyboard { layouts, options }
    }

    #[must_use]
    pub(super) fn kb_layout(&self) -> String {
        let layouts: Vec<&str> = self
            .layouts
            .iter()
            .map(|entry| entry.layout.as_str())
            .collect();
        layouts.join(LIST_SEPARATOR)
    }

    #[must_use]
    pub(super) fn kb_variant(&self) -> String {
        if self.layouts.iter().all(|entry| entry.variant.is_empty()) {
            return String::new();
        }
        let variants: Vec<&str> = self
            .layouts
            .iter()
            .map(|entry| entry.variant.as_str())
            .collect();
        variants.join(LIST_SEPARATOR)
    }

    #[must_use]
    pub(super) fn kb_options(&self) -> String {
        self.options.join(LIST_SEPARATOR)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layouts(names: &[(&str, &str)]) -> Vec<Layout> {
        names
            .iter()
            .map(|(layout, variant)| Layout {
                layout: (*layout).to_string(),
                variant: (*variant).to_string(),
            })
            .collect()
    }

    #[test]
    fn hyprlands_lists_read_as_layouts_with_their_variants() {
        let keyboard = Keyboard::of("us,de", ",nodeadkeys", "grp:alt_shift_toggle, caps:escape");
        assert_eq!(keyboard.kb_layout(), "us,de");
        assert_eq!(keyboard.kb_variant(), ",nodeadkeys");
        assert_eq!(keyboard.switch_with(), Some(SwitchKey::AltShift));
        assert_eq!(keyboard.caps(), CapsLockActs::Escape);
        let single = Keyboard::of("us", "", "");
        assert_eq!(single.layouts.len(), 1);
        assert_eq!(single.kb_variant(), "");
        assert_eq!(single.caps(), CapsLockActs::CapsLock);
    }

    #[test]
    fn the_layout_switch_key_is_named_as_shortcut_combos() {
        assert_eq!(
            layout_switch_combos("compose:ralt,grp:alt_space_toggle"),
            ["ALT+space"]
        );
        assert!(layout_switch_combos("grp:caps_toggle").is_empty());
        assert!(layout_switch_combos("").is_empty());
    }

    #[test]
    fn a_second_layout_brings_a_switch_key_and_the_last_one_takes_it_away() {
        let single = Keyboard::of("us", "", "compose:ralt");
        let two = single.after(&KeyboardAsk {
            layouts: Some(layouts(&[("us", ""), ("de", "")])),
            ..KeyboardAsk::default()
        });
        assert_eq!(two.kb_options(), "compose:ralt,grp:alt_space_toggle");
        let back = two.after(&KeyboardAsk {
            layouts: Some(layouts(&[("de", "")])),
            ..KeyboardAsk::default()
        });
        assert_eq!(back.kb_options(), "compose:ralt");
    }

    #[test]
    fn a_switch_key_of_the_systems_own_stays_until_another_is_picked() {
        let system = Keyboard::of("ru,us", "", "grp:alt_caps_toggle");
        let reordered = system.after(&KeyboardAsk {
            layouts: Some(layouts(&[("us", ""), ("ru", "")])),
            ..KeyboardAsk::default()
        });
        assert_eq!(reordered.kb_options(), "grp:alt_caps_toggle");
        let picked = system.after(&KeyboardAsk {
            switch_with: Some(SwitchKey::CtrlShift),
            ..KeyboardAsk::default()
        });
        assert_eq!(picked.kb_options(), "grp:ctrl_shift_toggle");
    }

    #[test]
    fn caps_lock_acts_as_one_thing_and_never_while_it_switches_layouts() {
        let keyboard = Keyboard::of("us", "", "ctrl:nocaps");
        let escape = keyboard.after(&KeyboardAsk {
            caps: Some(CapsLockActs::Escape),
            ..KeyboardAsk::default()
        });
        assert_eq!(escape.kb_options(), "caps:escape");
        let plain = escape.after(&KeyboardAsk {
            caps: Some(CapsLockActs::CapsLock),
            ..KeyboardAsk::default()
        });
        assert_eq!(plain.kb_options(), "");
        let switching =
            Keyboard::of("us,de", "", "caps:escape,grp:alt_space_toggle").after(&KeyboardAsk {
                switch_with: Some(SwitchKey::CapsLock),
                caps: Some(CapsLockActs::Ctrl),
                ..KeyboardAsk::default()
            });
        assert_eq!(switching.kb_options(), "grp:caps_toggle");
        let kept = Keyboard::of("us,de", "", "grp:caps_toggle").after(&KeyboardAsk {
            caps: Some(CapsLockActs::Escape),
            ..KeyboardAsk::default()
        });
        assert_eq!(kept.kb_options(), "grp:caps_toggle");
    }

    #[test]
    fn names_outside_the_choices_are_bad_requests() {
        assert_eq!(
            "alt_space".parse::<SwitchKey>().unwrap(),
            SwitchKey::AltSpace
        );
        assert_eq!(
            "escape".parse::<CapsLockActs>().unwrap(),
            CapsLockActs::Escape
        );
        assert_eq!(
            "win_space".parse::<SwitchKey>().unwrap_err().code,
            "bad_request"
        );
        assert_eq!(
            "shift".parse::<CapsLockActs>().unwrap_err().code,
            "bad_request"
        );
    }
}
