use super::card::{Card, CardAction};
use super::choice::{Action, Choice, PackageChange, Restart, Source};
use super::facts::Facts;
use super::kernel_packages::KernelPackages;
use super::nvidia::{self, Missing};
use super::nvidia_card::{self, Standing};
use super::out_of_tree;
use super::pci_function::PciFunction;

const SIGNED_ONLY: &str = "This computer only starts signed drivers";
const NVIDIA_TITLE: &str = "NVIDIA driver";
const REST_TITLE: &str = "NVIDIA driver for every Linux";
const WL_TITLE: &str = "Broadcom driver";
const WL: &str = "wl";
const ONLINE_ONCE: &str = "Plug in a network cable, or connect your phone by USB and turn on USB \
                           tethering. You only need it once.";

#[derive(Debug)]
pub(super) struct Offered {
    pub(super) card: Card,
    pub(super) choices: Vec<Choice>,
}

#[must_use]
pub(super) fn may_have_a_driver(function: &PciFunction) -> bool {
    (nvidia::is_nvidia_graphics(function) && nvidia::has_open_module(function))
        || out_of_tree::wl_may_drive(function)
}

#[must_use]
pub(super) fn offered(facts: &Facts, function: &PciFunction) -> Option<Offered> {
    if nvidia::is_nvidia_graphics(function) {
        Some(nvidia(facts, function))
    } else if facts.wl_devices.contains(&function.address) {
        Some(broadcom(facts, function))
    } else {
        None
    }
}

fn nvidia(facts: &Facts, function: &PciFunction) -> Offered {
    let module = ModuleState::of(facts, &nvidia::PACKAGES);
    let restart = module.restart(facts, facts.loaded.nvidia);
    let standing = Standing::of(facts, function, module.installed(), restart);
    Offered {
        card: nvidia_card::card(facts, function, standing),
        choices: match standing {
            Standing::OffFromElsewhere(_)
            | Standing::FromElsewhere
            | Standing::UnusedFromElsewhere
            | Standing::TooOld => Vec::new(),
            _ => nvidia_choices(facts, function, &module, restart),
        },
    }
}

fn broadcom(facts: &Facts, function: &PciFunction) -> Offered {
    let choice = wl_choice(facts, function);
    Offered {
        card: wl_card(facts, &choice),
        choices: vec![choice],
    }
}

fn wl_card(facts: &Facts, choice: &Choice) -> Card {
    let remove = |label: &str| CardAction::change(WL, label);
    if choice.unavailable.is_some() {
        return Card::new(
            "This card needs a driver, but it can't be used here, because this computer only \
             starts signed drivers.",
            vec![],
        );
    }
    match (choice.installed, choice.restart) {
        (_, Restart::ToFinish) => Card::new(
            "The driver is removed. Restart to finish.",
            vec![CardAction::restart()],
        ),
        (true, Restart::ToUse) => Card::new(
            "The driver is installed. Restart to turn on Wi-Fi.",
            vec![remove("Remove"), CardAction::restart()],
        ),
        (true, Restart::None) if choice.in_use => {
            Card::new("Uses Broadcom's driver.", vec![remove("Remove the driver")])
        }
        (true, Restart::None) => Card::new(
            "Broadcom's driver is installed but isn't running.",
            vec![remove("Remove the driver")],
        ),
        (false, _) => {
            let install = vec![CardAction::change(WL, "Install").primary()];
            if facts.online {
                Card::new("This card needs a driver before you can use it.", install)
            } else {
                Card::new(
                    "This card needs a driver, and downloading it needs the internet.",
                    install,
                )
                .with_note(Some(ONLINE_ONCE))
            }
        }
    }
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

    fn restart(&self, facts: &Facts, loaded: bool) -> Restart {
        Restart::of_module(self.newest_install, facts.machine.booted_at, loaded)
    }

    fn action(&self) -> Action {
        if self.installed() {
            Action::Remove
        } else {
            Action::Install
        }
    }
}

fn nvidia_choices(
    facts: &Facts,
    function: &PciFunction,
    module: &ModuleState,
    restart: Restart,
) -> Vec<Choice> {
    let removal = PackageChange::Remove(nvidia::to_remove(&facts.installed));
    let built_in = Choice {
        id: "builtin".into(),
        label: "Built-in driver".into(),
        in_use: function.driver.as_deref() == Some(nvidia::BUILT_IN_MODULE),
        installed: true,
        source: Source::PartOfMars,
        restart: Restart::None,
        action: module.installed().then_some(Action::Use),
        unavailable: None,
        title: NVIDIA_TITLE.into(),
        change: module.installed().then(|| removal.clone()),
    };
    let change = if module.installed() {
        removal
    } else {
        PackageChange::Install(nvidia::to_install(&facts.machine.kernels, &facts.installed))
    };
    let own = Choice {
        id: "nvidia".into(),
        label: NVIDIA_TITLE.into(),
        in_use: function.driver.as_deref() == Some(nvidia::MODULE),
        installed: module.installed(),
        source: Source::Recommended,
        restart,
        action: Some(module.action()),
        unavailable: (facts.machine.signed_only && !module.installed()).then_some(SIGNED_ONLY),
        title: NVIDIA_TITLE.into(),
        change: Some(change),
    };
    let rest = nvidia_rest(facts, &own);
    [built_in, own].into_iter().chain(rest).collect()
}

fn nvidia_rest(facts: &Facts, own: &Choice) -> Option<Choice> {
    let missing = nvidia::missing_for_kernels(&facts.machine.kernels, &facts.installed);
    let Missing::Packages(packages) = missing else {
        return None;
    };
    own.installed.then(|| Choice {
        id: nvidia_card::REST.into(),
        label: REST_TITLE.into(),
        title: REST_TITLE.into(),
        in_use: false,
        installed: false,
        action: Some(Action::Install),
        change: Some(PackageChange::Install(packages)),
        ..own.clone()
    })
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
        id: WL.into(),
        label: WL_TITLE.into(),
        in_use: function.driver.as_deref() == Some(out_of_tree::WL_MODULE),
        installed: module.installed(),
        source: Source::Recommended,
        restart: module.restart(facts, facts.loaded.wl),
        action: Some(module.action()),
        unavailable: (facts.machine.signed_only && !module.installed()).then_some(SIGNED_ONLY),
        title: WL_TITLE.into(),
        change: Some(change),
    }
}
