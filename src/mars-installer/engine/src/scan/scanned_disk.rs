use mars_install_proto::Disk;
use mars_install_proto::DiskId;
use mars_install_proto::Firmware;
use mars_install_proto::Machine;

use super::DeviceNumber;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    pub firmware: Firmware,
    pub secure_boot: bool,
    pub disks: Vec<ScannedDisk>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedDisk {
    pub view: Disk,
    pub device_number: DeviceNumber,
}

impl Scan {
    #[must_use]
    pub fn machine(&self) -> Machine {
        Machine {
            firmware: self.firmware,
            secure_boot: self.secure_boot,
            disks: self.disks.iter().map(|disk| disk.view.clone()).collect(),
        }
    }

    #[must_use]
    pub fn find_again(
        &self,
        id: &DiskId,
        sequence: u64,
        path: Option<&str>,
    ) -> Option<(usize, &ScannedDisk)> {
        self.disks.iter().enumerate().find(|(_, disk)| {
            disk.view.id == *id
                && disk.view.sequence == Some(sequence)
                && path.is_none_or(|path| disk.view.path == path)
        })
    }

    #[must_use]
    pub fn disk(&self, id: &DiskId) -> Option<&ScannedDisk> {
        self.disks.iter().find(|disk| disk.view.id == *id)
    }
}
