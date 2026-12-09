pub(crate) struct PowerMode {
    pub profile: &'static str,
    pub label: &'static str,
    pub glyph: &'static str,
    pub osd_icon: &'static str,
    rest_on_battery: &'static str,
    rest_on_charger: &'static str,
    needs_firmware: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PoweredBy {
    Battery,
    Charger,
}

impl PoweredBy {
    #[must_use]
    pub(crate) fn from_on_ac(on_ac: bool) -> PoweredBy {
        if on_ac {
            PoweredBy::Charger
        } else {
            PoweredBy::Battery
        }
    }
}

const MODES: [PowerMode; 4] = [
    PowerMode {
        profile: "low-power",
        label: "Low power",
        glyph: "\u{F032A}",
        osd_icon: "power-profile-power-saver-symbolic",
        rest_on_battery: "power",
        rest_on_charger: "power",
        needs_firmware: false,
    },
    PowerMode {
        profile: "quiet",
        label: "Quiet",
        glyph: "\u{F0594}",
        osd_icon: "weather-clear-night-symbolic",
        rest_on_battery: "balance_power",
        rest_on_charger: "balance_power",
        needs_firmware: true,
    },
    PowerMode {
        profile: "balanced",
        label: "Balanced",
        glyph: "\u{F05D1}",
        osd_icon: "power-profile-balanced-symbolic",
        rest_on_battery: "balance_power",
        rest_on_charger: "balance_performance",
        needs_firmware: false,
    },
    PowerMode {
        profile: "performance",
        label: "Performance",
        glyph: "\u{F04C5}",
        osd_icon: "power-profile-performance-symbolic",
        rest_on_battery: "performance",
        rest_on_charger: "performance",
        needs_firmware: false,
    },
];

#[must_use]
pub(crate) fn mode(profile: &str) -> Option<&'static PowerMode> {
    MODES.iter().find(|m| m.profile == profile)
}

#[must_use]
pub(crate) fn resting_preference(profile: &str, powered_by: PoweredBy) -> Option<&'static str> {
    mode(profile).map(|mode| match powered_by {
        PoweredBy::Battery => mode.rest_on_battery,
        PoweredBy::Charger => mode.rest_on_charger,
    })
}

pub(crate) fn modes_without_firmware<'a>(
    energy_preferences: &'a [&'a str],
) -> impl Iterator<Item = &'static PowerMode> + 'a {
    MODES.iter().filter(|mode| {
        !mode.needs_firmware
            && energy_preferences.contains(&mode.rest_on_battery)
            && energy_preferences.contains(&mode.rest_on_charger)
    })
}
