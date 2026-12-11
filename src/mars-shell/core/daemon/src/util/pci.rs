use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::util::sysfs;

pub const NAMES: &str = "/usr/share/hwdata/pci.ids";
const HEX_PREFIX: &str = "0x";
const VENDOR_FIELD: &str = "vendor";
const DEVICE_FIELD: &str = "device";
const CLASS_FIELD: &str = "class";
const DEVICE_LINK: &str = "device";
const DRIVER_LINK: &str = "driver";
const NAME_GAP: &str = "  ";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceClass {
    folder: &'static str,
    prefix: &'static str,
}

pub const GRAPHICS: DeviceClass = DeviceClass {
    folder: "sys/class/drm",
    prefix: "card",
};
pub const ACCELERATORS: DeviceClass = DeviceClass {
    folder: "sys/class/accel",
    prefix: "accel",
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciId {
    pub vendor: u16,
    pub device: u16,
}

impl PciId {
    #[must_use]
    pub fn read(device: &Path) -> Option<PciId> {
        Some(PciId {
            vendor: u16::try_from(hex_field(device, VENDOR_FIELD)?).ok()?,
            device: u16::try_from(hex_field(device, DEVICE_FIELD)?).ok()?,
        })
    }

    #[must_use]
    pub fn name_in(self, names: &str) -> Option<String> {
        let vendor = format!("{:04x}", self.vendor);
        let device = format!("{:04x}", self.device);
        let mut in_vendor = false;
        for line in names
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
        {
            if !line.starts_with('\t') {
                in_vendor = line.starts_with(&vendor);
                continue;
            }
            let Some(entry) = line.strip_prefix('\t').filter(|_| in_vendor) else {
                continue;
            };
            if let Some(name) = entry
                .strip_prefix(&device)
                .and_then(|rest| rest.strip_prefix(NAME_GAP))
            {
                return Some(name.trim().to_string());
            }
        }
        None
    }
}

impl fmt::Display for PciId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:04x}:{:04x}", self.vendor, self.device)
    }
}

#[must_use]
pub fn class_code(device: &Path) -> Option<u32> {
    hex_field(device, CLASS_FIELD)
}

#[must_use]
pub fn bound_driver(device: &Path) -> Option<String> {
    let target = fs::read_link(device.join(DRIVER_LINK)).ok()?;
    Some(target.file_name()?.to_str()?.to_string())
}

#[must_use]
pub fn devices(system_root: &Path, class: DeviceClass) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(system_root.join(class.folder)) else {
        return Vec::new();
    };
    let mut devices: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix(class.prefix))
                .is_some_and(|number| {
                    !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
                })
        })
        .map(|entry| entry.path().join(DEVICE_LINK))
        .collect();
    devices.sort();
    devices
}

fn hex_field(device: &Path, field: &str) -> Option<u32> {
    let text = sysfs::text(&device.join(field))?;
    u32::from_str_radix(text.trim_start_matches(HEX_PREFIX), 16).ok()
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process;

    use super::*;

    const ARC: PciId = PciId {
        vendor: 0x8086,
        device: 0x64a0,
    };

    fn write(file: &Path, text: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, format!("{text}\n")).unwrap();
    }

    #[test]
    fn a_pci_name_is_found_under_its_vendor_only() {
        let names = "1002  AMD\n\t64a0  Not this one\n8086  Intel Corporation\n# a note\n\t643e  Some NPU\n\t64a0  Arc Graphics 130V/140V GPU\n\t\t1234 5678  Subsystem\n";
        assert_eq!(
            ARC.name_in(names).as_deref(),
            Some("Arc Graphics 130V/140V GPU")
        );
        let unknown = PciId {
            device: 0xffff,
            ..ARC
        };
        assert_eq!(unknown.name_in(names), None);
    }

    #[test]
    fn an_id_shows_as_vendor_and_device_in_four_hex_digits() {
        let broadcom = PciId {
            vendor: 0x14e4,
            device: 0x43a0,
        };
        assert_eq!(broadcom.to_string(), "14e4:43a0");
    }

    #[test]
    fn a_class_lists_its_numbered_devices_in_order_with_their_ids() {
        let root = env::temp_dir().join(format!("util-pci-{}", process::id()));
        let cards = root.join(GRAPHICS.folder);
        for card in ["card1", "card0"] {
            write(&cards.join(card).join("device/vendor"), "0x8086");
            write(&cards.join(card).join("device/device"), "0x64A0");
            write(&cards.join(card).join("device/class"), "0x030000");
        }
        fs::create_dir_all(cards.join("card0-eDP-1")).unwrap();
        fs::create_dir_all(cards.join("renderD128")).unwrap();
        let found = devices(&root, GRAPHICS);
        let ids: Vec<Option<PciId>> = found.iter().map(|device| PciId::read(device)).collect();
        let classes: Vec<Option<u32>> = found.iter().map(|device| class_code(device)).collect();
        let none_found = devices(&root, ACCELERATORS);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            found,
            [cards.join("card0/device"), cards.join("card1/device")]
        );
        assert_eq!(ids, [Some(ARC), Some(ARC)]);
        assert_eq!(classes, [Some(0x0003_0000), Some(0x0003_0000)]);
        assert!(none_found.is_empty());
    }
}
