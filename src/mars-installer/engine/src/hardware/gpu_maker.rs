use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;
use serde::Serialize;

const PCI_DEVICES: &str = "bus/pci/devices";
const DISPLAY_CLASS_PREFIX: &str = "0x03";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuMaker {
    Intel,
    Amd,
    Nvidia,
}

impl GpuMaker {
    const ALL: [Self; 3] = [Self::Intel, Self::Amd, Self::Nvidia];

    fn pci_vendor(self) -> &'static str {
        match self {
            Self::Intel => "0x8086",
            Self::Amd => "0x1002",
            Self::Nvidia => "0x10de",
        }
    }

    pub(super) fn packages_txt_mark(self) -> &'static str {
        match self {
            Self::Intel => "gpu-intel:",
            Self::Amd => "gpu-amd:",
            Self::Nvidia => "gpu-nvidia:",
        }
    }

    pub(super) fn with_mark(mark: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|maker| maker.packages_txt_mark() == mark)
    }

    pub(super) fn in_this_machine(sys: &Path) -> io::Result<BTreeSet<Self>> {
        let mut makers = BTreeSet::new();
        for device in fs::read_dir(sys.join(PCI_DEVICES))? {
            let device = device?.path();
            let is_display = fs::read_to_string(device.join("class"))
                .is_ok_and(|class| class.trim().starts_with(DISPLAY_CLASS_PREFIX));
            if !is_display {
                continue;
            }
            let vendor = fs::read_to_string(device.join("vendor"))?;
            makers.extend(
                Self::ALL
                    .into_iter()
                    .filter(|maker| maker.pci_vendor() == vendor.trim()),
            );
        }
        Ok(makers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(sys: &Path, name: &str, class: &str, vendor: &str) {
        let dir = sys.join(PCI_DEVICES).join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("class"), format!("{class}\n")).unwrap();
        fs::write(dir.join("vendor"), format!("{vendor}\n")).unwrap();
    }

    #[test]
    fn only_display_devices_name_a_maker() {
        let sys = tempfile::tempdir().unwrap();
        device(sys.path(), "0000:00:02.0", "0x030000", "0x8086");
        device(sys.path(), "0000:00:1f.3", "0x040380", "0x8086");
        device(sys.path(), "0000:01:00.0", "0x030200", "0x10de");
        device(sys.path(), "0000:02:00.0", "0x020000", "0x1002");
        assert_eq!(
            GpuMaker::in_this_machine(sys.path()).unwrap(),
            BTreeSet::from([GpuMaker::Intel, GpuMaker::Nvidia])
        );
    }
}
