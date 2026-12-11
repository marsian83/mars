use serde_json::{Value, json};

use super::choice::{Action, Choice, PackageChange, Restart, Source};
use super::facts::Facts;
use super::kernel_packages::KernelPackages;
use super::microcode;
use super::nvidia;
use super::out_of_tree;
use super::pci_function::{self, Group, PciFunction};

const CPU_ID: &str = "cpu";
const SIGNED_ONLY: &str = "This system only loads signed drivers";
const OLD_NVIDIA: &str = "NVIDIA no longer makes a driver Mars can use for this card.";
const HYBRID_BATTERY: &str = "Uses more battery: apps that use graphics can wake the NVIDIA card.";
const NVIDIA_TITLE: &str = "NVIDIA driver";
const WL_TITLE: &str = "Broadcom driver";
const MICROCODE_TITLE: &str = "Microcode updates";
const FIRMWARE_MISSING: &str = ", firmware missing";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Graphics,
    Network,
    Sound,
    Processor,
}

#[derive(Clone, Debug)]
pub(super) struct Device {
    pub(super) id: String,
    pub(super) kind: Kind,
    pub(super) name: String,
    pub(super) driver: String,
    pub(super) note: Option<&'static str>,
    pub(super) choices: Vec<Choice>,
}

impl Kind {
    const IN_ORDER: [Kind; 4] = [Kind::Graphics, Kind::Network, Kind::Sound, Kind::Processor];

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
            Kind::Processor => "processor",
        }
    }
}

impl Device {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "driver": self.driver,
            "note": self.note,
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
    devices.push(processor(facts));
    devices
}

#[must_use]
pub(super) fn groups_json(devices: &[Device]) -> Value {
    Kind::IN_ORDER
        .iter()
        .filter_map(|kind| {
            let in_group: Vec<Value> = devices
                .iter()
                .filter(|device| device.kind == *kind)
                .map(Device::to_json)
                .collect();
            (!in_group.is_empty()).then(|| json!({"kind": kind.as_str(), "devices": in_group}))
        })
        .collect()
}

fn pci_device(facts: &Facts, function: &PciFunction) -> Device {
    let mut device = Device {
        id: pci_function::id_of(&function.address),
        kind: Kind::of(function.group),
        name: facts
            .names
            .get(&function.address)
            .cloned()
            .unwrap_or_else(|| format!("Device {}", function.id)),
        driver: driver_line(facts, function),
        note: None,
        choices: Vec::new(),
    };
    if nvidia::is_nvidia_graphics(function) {
        if nvidia::has_open_module(function) {
            device.choices = nvidia_choices(facts, function);
        } else {
            device.note = Some(OLD_NVIDIA);
        }
    } else if facts.wl_devices.contains(&function.address) {
        device.choices = vec![wl_choice(facts, function)];
    }
    device
}

fn driver_line(facts: &Facts, function: &PciFunction) -> String {
    let line = match function.driver.as_deref() {
        None => return "No driver".to_string(),
        Some(nvidia::MODULE) => match &facts.loaded.nvidia_version {
            Some(version) => format!("NVIDIA driver {version}"),
            None => NVIDIA_TITLE.to_string(),
        },
        Some(nvidia::BUILT_IN_MODULE) => "Built-in driver (nouveau, NVK)".to_string(),
        Some(out_of_tree::WL_MODULE) => WL_TITLE.to_string(),
        Some(module) => format!("Built-in driver ({module})"),
    };
    if facts.missing_firmware.contains(&function.address) {
        return format!("{line}{FIRMWARE_MISSING}");
    }
    line
}

struct ModuleState {
    packages: Vec<&'static str>,
    newest_install: Option<i64>,
}

impl ModuleState {
    fn of(facts: &Facts, packages: &KernelPackages) -> ModuleState {
        let packages = packages.installed_module_packages(&facts.installed);
        let newest_install = packages
            .iter()
            .filter_map(|name| facts.installed.package(name))
            .map(|package| package.installed_at)
            .max();
        ModuleState {
            packages,
            newest_install,
        }
    }

    fn installed(&self) -> bool {
        !self.packages.is_empty()
    }

    fn action(&self) -> Action {
        if self.installed() {
            Action::Remove
        } else {
            Action::Install
        }
    }
}

fn nvidia_choices(facts: &Facts, function: &PciFunction) -> Vec<Choice> {
    let module = ModuleState::of(facts, &nvidia::PACKAGES);
    let removal = PackageChange::Remove(nvidia::to_remove(&facts.installed));
    let built_in = Choice {
        id: "builtin",
        label: "Built-in driver",
        why: "Part of the kernel (nouveau with NVK). Works with every kernel and lets the card \
              sleep when nothing uses it.",
        warn: None,
        in_use: function.driver.as_deref() == Some(nvidia::BUILT_IN_MODULE),
        installed: true,
        source: Source::PartOfMars,
        restart: Restart::None,
        action: module.installed().then_some(Action::Use),
        unavailable: None,
        title: NVIDIA_TITLE,
        change: module.installed().then(|| removal.clone()),
    };
    let change = if module.installed() {
        removal
    } else {
        PackageChange::Install(nvidia::to_install(&facts.machine.kernels, &facts.installed))
    };
    let own = Choice {
        id: "nvidia",
        label: NVIDIA_TITLE,
        why: "NVIDIA's open kernel module: faster games, 3D and video. Built again for each \
              kernel update.",
        warn: facts.machine.is_hybrid().then_some(HYBRID_BATTERY),
        in_use: function.driver.as_deref() == Some(nvidia::MODULE),
        installed: module.installed(),
        source: Source::Recommended,
        restart: Restart::of_module(
            module.newest_install,
            facts.machine.booted_at,
            facts.loaded.nvidia,
        ),
        action: Some(module.action()),
        unavailable: (facts.machine.signed_only && !module.installed()).then_some(SIGNED_ONLY),
        title: NVIDIA_TITLE,
        change: Some(change),
    };
    vec![built_in, own]
}

fn wl_choice(facts: &Facts, function: &PciFunction) -> Choice {
    let module = ModuleState::of(facts, &out_of_tree::WL_PACKAGES);
    let change = if module.installed() {
        PackageChange::Remove(
            module
                .packages
                .iter()
                .map(|name| (*name).to_string())
                .collect(),
        )
    } else {
        PackageChange::Install(
            out_of_tree::WL_PACKAGES
                .for_kernels(&facts.machine.kernels)
                .into_iter()
                .filter(|name| !facts.installed.has(name))
                .collect(),
        )
    };
    Choice {
        id: "wl",
        label: WL_TITLE,
        why: "Broadcom's own driver for this Wi-Fi chip, which the kernel has no working \
              driver for.",
        warn: None,
        in_use: function.driver.as_deref() == Some(out_of_tree::WL_MODULE),
        installed: module.installed(),
        source: Source::Recommended,
        restart: Restart::of_module(
            module.newest_install,
            facts.machine.booted_at,
            facts.loaded.wl,
        ),
        action: Some(module.action()),
        unavailable: (facts.machine.signed_only && !module.installed()).then_some(SIGNED_ONLY),
        title: WL_TITLE,
        change: Some(change),
    }
}

fn processor(facts: &Facts) -> Device {
    let package = microcode::package_for(facts.machine.cpu_maker);
    let installed = package.and_then(|name| facts.installed.package(name));
    let driver = if installed.is_some() {
        "Microcode updates load at every start"
    } else {
        "No microcode updates"
    };
    let choices = package
        .map(|name| Choice {
            id: "microcode",
            label: MICROCODE_TITLE,
            why: "Fixes from the processor's maker for bugs and security holes, loaded at \
                  every start.",
            warn: None,
            in_use: installed
                .is_some_and(|package| package.installed_at <= facts.machine.booted_at),
            installed: installed.is_some(),
            source: Source::Recommended,
            restart: match installed {
                Some(package) if package.installed_at > facts.machine.booted_at => Restart::ToUse,
                _ => Restart::None,
            },
            action: installed.is_none().then_some(Action::Install),
            unavailable: None,
            title: MICROCODE_TITLE,
            change: installed
                .is_none()
                .then(|| PackageChange::Install(vec![name.to_string()])),
        })
        .into_iter()
        .collect();
    Device {
        id: CPU_ID.to_string(),
        kind: Kind::Processor,
        name: facts.cpu_name(),
        driver: driver.to_string(),
        note: None,
        choices,
    }
}
