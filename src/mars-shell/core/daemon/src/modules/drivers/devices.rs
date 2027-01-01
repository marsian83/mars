use std::collections::HashSet;

use serde_json::{Value, json};

use super::card::{Card, CardAction};
use super::catalog_devices;
use super::choice::{Action, Choice, PackageChange, Restart, Source};
use super::facts::Facts;
use super::listed_only::ListedOnly;
use super::makers;
use super::microcode;
use super::module_drivers;
use super::pci_function::{self, Group, PciFunction};

const CPU_ID: &str = "cpu";
const MICROCODE: &str = "microcode";
const MICROCODE_TITLE: &str = "Microcode updates";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Graphics,
    Network,
    Sound,
    Fingerprint,
    Bluetooth,
    Camera,
    Processor,
}

#[derive(Clone, Debug)]
pub(super) struct Device {
    pub(super) id: String,
    pub(super) kind: Kind,
    pub(super) name: String,
    pub(super) module: Option<String>,
    pub(super) runs_the_desktop: bool,
    pub(super) lacks_firmware: bool,
    pub(super) waits_for_restart: bool,
    pub(super) card: Option<Card>,
    pub(super) choices: Vec<Choice>,
}

impl Kind {
    const IN_ORDER: [Kind; 7] = [
        Kind::Graphics,
        Kind::Network,
        Kind::Sound,
        Kind::Fingerprint,
        Kind::Bluetooth,
        Kind::Camera,
        Kind::Processor,
    ];

    fn of(group: Group) -> Kind {
        match group {
            Group::Graphics => Kind::Graphics,
            Group::Network => Kind::Network,
            Group::Sound => Kind::Sound,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Kind::Graphics => "graphics",
            Kind::Network => "network",
            Kind::Sound => "sound",
            Kind::Fingerprint => "fingerprint",
            Kind::Bluetooth => "bluetooth",
            Kind::Camera => "camera",
            Kind::Processor => "processor",
        }
    }

    #[must_use]
    pub(super) fn heading(self) -> &'static str {
        match self {
            Kind::Graphics => "Graphics",
            Kind::Network => "Wi-Fi",
            Kind::Sound => "Sound",
            Kind::Fingerprint => "Fingerprint",
            Kind::Bluetooth => "Bluetooth",
            Kind::Camera => "Camera",
            Kind::Processor => "Processor",
        }
    }
}

impl Device {
    #[must_use]
    pub(super) fn about(&self) -> String {
        let mut words = vec![self.kind.heading()];
        if self.runs_the_desktop {
            words.push("runs the desktop");
        }
        if self.lacks_firmware {
            words.push("firmware missing");
        }
        if self.waits_for_restart {
            words.push("newer fixes load at the next restart");
        }
        words.join(", ")
    }

    #[must_use]
    pub(super) fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "kind": self.kind.as_str(),
            "heading": self.kind.heading(),
            "name": self.name,
            "about": self.about(),
            "module": self.module,
            "card": self.card.as_ref().map(Card::to_json),
            "choices": self.choices.iter().map(Choice::to_json).collect::<Vec<Value>>(),
        })
    }
}

#[must_use]
pub(super) fn devices(facts: &Facts) -> Vec<Device> {
    let mut devices: Vec<Device> = facts
        .machine
        .functions
        .iter()
        .map(|function| pci_device(facts, function))
        .collect();
    devices.extend(catalog_devices::devices(facts));
    let named: HashSet<String> = devices.iter().map(|device| device.id.clone()).collect();
    let others = facts.listed_only.iter();
    devices.extend(
        others
            .filter(|device| !named.contains(&device.id))
            .map(listed_only),
    );
    devices.push(processor(facts));
    devices.sort_by_key(|device| Kind::IN_ORDER.iter().position(|kind| *kind == device.kind));
    devices
}

fn pci_device(facts: &Facts, function: &PciFunction) -> Device {
    let (card, choices) = match module_drivers::offered(facts, function) {
        Some(offered) => (Some(offered.card), offered.choices),
        None => (None, Vec::new()),
    };
    Device {
        id: pci_function::id_of(&function.address),
        kind: Kind::of(function.group),
        name: facts
            .names
            .get(&function.address)
            .cloned()
            .unwrap_or_else(|| unnamed(function)),
        module: function.driver.clone(),
        runs_the_desktop: facts.graphics.desktop_card.as_ref() == Some(&function.address),
        lacks_firmware: !function.runs_a_radio
            && facts.missing_firmware.contains(&function.address),
        waits_for_restart: false,
        card,
        choices,
    }
}

fn unnamed(function: &PciFunction) -> String {
    let maker = makers::name_of(function.id.vendor).unwrap_or("Unknown");
    format!("{maker} {} device", Kind::of(function.group).as_str())
}

fn listed_only(device: &ListedOnly) -> Device {
    Device {
        id: device.id.clone(),
        kind: device.kind,
        name: device.name.clone(),
        module: device.module.clone(),
        runs_the_desktop: false,
        lacks_firmware: false,
        waits_for_restart: false,
        card: None,
        choices: Vec::new(),
    }
}

fn processor(facts: &Facts) -> Device {
    let package = microcode::package_for(facts.machine.cpu_maker);
    let installed = package.and_then(|name| facts.installed.package(name));
    let waits = installed.is_some_and(|package| package.installed_at > facts.machine.booted_at);
    let choice = package.filter(|_| installed.is_none()).map(|name| Choice {
        id: MICROCODE.into(),
        label: MICROCODE_TITLE.into(),
        in_use: false,
        installed: false,
        source: Source::Recommended,
        restart: Restart::None,
        action: Some(Action::Install),
        unavailable: None,
        title: MICROCODE_TITLE.into(),
        change: Some(PackageChange::Install(vec![name.to_string()])),
    });
    let card = if choice.is_some() {
        Some(Card::new(
            "This processor's security fixes aren't installed. They load at every start.",
            vec![CardAction::change(MICROCODE, "Install the fixes").primary()],
        ))
    } else {
        None
    };
    Device {
        id: CPU_ID.to_string(),
        kind: Kind::Processor,
        name: facts.cpu_name(),
        module: package
            .filter(|_| installed.is_some())
            .map(ToString::to_string),
        runs_the_desktop: false,
        lacks_firmware: false,
        waits_for_restart: waits,
        card,
        choices: choice.into_iter().collect(),
    }
}
