#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SwitchFile {
    GalaxyBookAttribute,
    BatteryChargeTypes,
}

pub(crate) const CHARGE_TYPE_STANDARD: &str = "Standard";
const CHARGE_TYPE_LONG_LIFE: &str = "Long_Life";
pub(crate) const CHARGE_TYPE_CUSTOM: &str = "Custom";

#[derive(Clone, Copy)]
pub(crate) struct ChargeTypes<'a>(pub &'a str);

impl<'a> ChargeTypes<'a> {
    #[must_use]
    pub(crate) fn lists(self, charge_type: &str) -> bool {
        self.0
            .split_whitespace()
            .any(|listed| listed.trim_matches(['[', ']']) == charge_type)
    }

    #[must_use]
    pub(crate) fn active(self) -> Option<&'a str> {
        self.0
            .split_whitespace()
            .find_map(|listed| listed.strip_prefix('[')?.strip_suffix(']'))
    }
}

impl SwitchFile {
    #[must_use]
    pub(crate) fn value(self, on: bool) -> &'static str {
        match (self, on) {
            (SwitchFile::GalaxyBookAttribute, true) => "1",
            (SwitchFile::GalaxyBookAttribute, false) => "0",
            (SwitchFile::BatteryChargeTypes, true) => CHARGE_TYPE_LONG_LIFE,
            (SwitchFile::BatteryChargeTypes, false) => CHARGE_TYPE_STANDARD,
        }
    }

    #[must_use]
    pub(crate) fn is_on(self, content: &str) -> bool {
        match self {
            SwitchFile::GalaxyBookAttribute => content == self.value(true),
            SwitchFile::BatteryChargeTypes => {
                ChargeTypes(content).active() == Some(self.value(true))
            }
        }
    }

    #[must_use]
    pub(crate) fn can_be_switched(self, content: &str) -> bool {
        match self {
            SwitchFile::GalaxyBookAttribute => true,
            SwitchFile::BatteryChargeTypes => [true, false]
                .iter()
                .all(|on| ChargeTypes(content).lists(self.value(*on))),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FirmwareSwitch {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub glyph: &'static str,
    pub file: SwitchFile,
}

pub(crate) const FIRMWARE_SWITCHES: [FirmwareSwitch; 3] = [
    FirmwareSwitch {
        id: "usb_charging",
        title: "USB charging when off",
        subtitle: "Charge devices from USB while the laptop is off",
        glyph: "\u{F0553}",
        file: SwitchFile::GalaxyBookAttribute,
    },
    FirmwareSwitch {
        id: "power_on_lid_open",
        title: "Power on with lid",
        subtitle: "Boot as soon as the lid is opened",
        glyph: "\u{F0322}",
        file: SwitchFile::GalaxyBookAttribute,
    },
    FirmwareSwitch {
        id: "long_life_charging",
        title: "Limit charging",
        subtitle: "Hold the battery at the level this laptop's maker set",
        glyph: "\u{F1210}",
        file: SwitchFile::BatteryChargeTypes,
    },
];
