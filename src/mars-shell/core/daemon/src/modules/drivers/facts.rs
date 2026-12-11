use std::collections::{HashMap, HashSet};
use std::fs;

use super::installed::{self, Installed};
use super::machine::{self, Machine};
use super::microcode;
use super::nvidia;
use super::out_of_tree;
use super::places::Places;
use super::trial_file::TrialState;
use crate::modules::about::hardware;
use crate::util::pci;

#[derive(Debug, Default)]
pub(super) struct Loaded {
    pub(super) nvidia: bool,
    pub(super) nvidia_version: Option<String>,
    pub(super) wl: bool,
}

#[derive(Debug)]
pub(super) struct Facts {
    pub(super) machine: Machine,
    pub(super) installed: Installed,
    pub(super) trial: TrialState,
    pub(super) loaded: Loaded,
    pub(super) names: HashMap<String, String>,
    pub(super) wl_devices: HashSet<String>,
    pub(super) missing_firmware: HashSet<String>,
    pub(super) online: bool,
}

impl Facts {
    #[must_use]
    pub(super) fn read(places: &Places, online: bool, missing_firmware: HashSet<String>) -> Facts {
        let machine = Machine::read(places);
        let installed = installed::read(&places.pacman_local(), |name| {
            nvidia::wanted(name)
                || out_of_tree::WL_PACKAGES.carrying_the_module.contains(&name)
                || microcode::wanted(name)
        });
        let pci_names = fs::read_to_string(places.system(pci::NAMES)).unwrap_or_default();
        let names = machine
            .functions
            .iter()
            .filter_map(|function| {
                let name = function.id.name_in(&pci_names)?;
                Some((
                    function.address.clone(),
                    hardware::marketing_name(&name).to_string(),
                ))
            })
            .collect();
        let wl_devices = machine
            .functions
            .iter()
            .filter(|function| {
                out_of_tree::wl_drives(function, || {
                    machine::modules_alias(places, &machine.running_release)
                })
            })
            .map(|function| function.address.clone())
            .collect();
        Facts {
            installed,
            trial: TrialState::read(&places.state_folder()),
            loaded: Loaded {
                nvidia: machine::module_loaded(places, nvidia::MODULE),
                nvidia_version: machine::module_version(places, nvidia::MODULE),
                wl: machine::module_loaded(places, out_of_tree::WL_MODULE),
            },
            names,
            wl_devices,
            missing_firmware,
            online,
            machine,
        }
    }

    #[must_use]
    pub(super) fn cpu_name(&self) -> String {
        hardware::without_trademarks(&self.machine.cpu_model)
    }

    #[must_use]
    pub(super) fn trial_bound(&self) -> bool {
        self.trial.bound(|address| {
            self.machine
                .functions
                .iter()
                .find(|function| function.address == address)
                .and_then(|function| function.driver.clone())
        })
    }
}
