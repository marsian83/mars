use serde::{Deserialize, Serialize};

use super::firmware::Firmware;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    #[default]
    Off,
    SetupMode,
    Pending,
    SwitchOff,
    On,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Enrolled {
    No,
    Earlier,
    ThisBoot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub(super) struct Installed {
    pub(super) image: bool,
    pub(super) sbctl: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub(super) struct Machine {
    #[serde(flatten)]
    pub(super) installed: Installed,
    pub(super) enrolled: Enrolled,
    pub(super) other_os: bool,
    pub(super) finished: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Seen {
    pub(super) state: State,
    pub(super) other_os: bool,
    pub(super) unfinished: bool,
    pub(super) sbctl: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct StateRead {
    pub(super) firmware: Firmware,
    pub(super) seen: Option<Seen>,
}

#[must_use]
pub(super) fn state_of(firmware: Firmware, machine: Machine) -> Option<Seen> {
    let keys_in = machine.enrolled != Enrolled::No;
    let Installed { image, sbctl } = machine.installed;
    if !image || (!sbctl && !keys_in) {
        return None;
    }
    let state = if firmware.secure_boot? {
        State::On
    } else {
        match machine.enrolled {
            Enrolled::ThisBoot => State::Pending,
            Enrolled::Earlier | Enrolled::No if firmware.setup_mode => State::SetupMode,
            Enrolled::Earlier => State::SwitchOff,
            Enrolled::No => State::Off,
        }
    };
    Some(Seen {
        state,
        other_os: machine.other_os,
        unfinished: keys_in && !machine.finished,
        sbctl,
    })
}
