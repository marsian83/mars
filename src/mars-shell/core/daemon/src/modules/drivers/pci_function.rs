use std::fs;
use std::path::Path;

use crate::util::pci;
use crate::util::pci::PciId;
use crate::util::sysfs;

const DEVICES: &str = "/sys/bus/pci/devices";
const ID_PREFIX: &str = "pci:";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Graphics,
    Network,
    Sound,
}

#[derive(Clone, Debug)]
pub(super) struct PciFunction {
    pub(super) address: String,
    pub(super) group: Group,
    pub(super) id: PciId,
    pub(super) modalias: String,
    pub(super) driver: Option<String>,
}

impl Group {
    #[must_use]
    fn of_class(class: u32) -> Option<Group> {
        match class >> 8 {
            0x0300 | 0x0302 => Some(Group::Graphics),
            0x0280 => Some(Group::Network),
            0x0401 | 0x0403 => Some(Group::Sound),
            _ => None,
        }
    }
}

#[must_use]
pub(super) fn id_of(address: &str) -> String {
    format!("{ID_PREFIX}{address}")
}

#[must_use]
pub(super) fn grouped_functions(root: &Path) -> Vec<PciFunction> {
    let devices = root.join(DEVICES.trim_start_matches('/'));
    let Ok(entries) = fs::read_dir(&devices) else {
        return Vec::new();
    };
    let mut functions: Vec<PciFunction> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| function_at(&entry.path()))
        .collect();
    functions.sort_by(|one, other| one.address.cmp(&other.address));
    functions
}

#[must_use]
pub(super) fn driver_of(root: &Path, address: &str) -> Option<String> {
    pci::bound_driver(&root.join(DEVICES.trim_start_matches('/')).join(address))
}

fn function_at(folder: &Path) -> Option<PciFunction> {
    let group = Group::of_class(pci::class_code(folder)?)?;
    Some(PciFunction {
        address: folder.file_name()?.to_str()?.to_string(),
        group,
        id: PciId::read(folder)?,
        modalias: sysfs::text(&folder.join("modalias")).unwrap_or_default(),
        driver: pci::bound_driver(folder),
    })
}
