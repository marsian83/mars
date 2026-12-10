mod blkid;
mod device_number;
mod disk_view;
mod in_use;
mod judge;
pub(crate) mod linux_fs;
mod live_medium;
mod lsblk;
mod neighbour;
pub(crate) mod ntfs;
mod part_kinds;
mod power;
mod scanned_disk;
mod survey;
mod system_view;
mod tool_text;
mod windows_esp;

use std::time::Duration;

use mars_install_proto::Firmware;

use crate::devices::Devices;
use crate::runner::RunError;
use crate::runner::Runner;
pub use device_number::DeviceNumber;
pub use power::PowerRefusal;
pub use power::live_power_supplies;
pub use power::mains_power;
pub use scanned_disk::Scan;
pub use scanned_disk::ScannedDisk;
pub use system_view::SystemView;

pub(crate) use linux_fs::estimated_ext_floor;
pub(crate) use linux_fs::read_btrfs_super;
pub(crate) use linux_fs::read_ext_super;
pub(crate) use linux_fs::resize2fs_floor;
pub(crate) use neighbour::mount_read_only;
pub(crate) use neighbour::unmount;
pub(crate) use part_kinds::MARS_BOOT_NAME;
pub(crate) use part_kinds::PartKind;
pub(crate) use part_kinds::XBOOTLDR_TYPE;
pub(crate) use survey::DiskSurvey;
pub(crate) use survey::PartFacts;
pub(crate) use survey::Survey;
pub(crate) use survey::SurveyInputs;
pub(crate) use survey::TableFacts;
pub(crate) use survey::normalised_id;
pub(crate) use survey::survey_machine;

const TOOL_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error(transparent)]
    Tool(#[from] RunError),
    #[error("{tool} failed with exit code {exit_code}")]
    ToolFailed { tool: String, exit_code: i32 },
    #[error("{tool} printed what could not be read: {source}")]
    Unreadable {
        tool: String,
        source: serde_json::Error,
    },
    #[error("reading {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
}

pub async fn scan<R: Runner, D: Devices>(
    runner: &R,
    devices: &D,
    system: &SystemView,
) -> Result<Scan, ScanError> {
    let firmware = if system.has_efi() {
        Firmware::Uefi
    } else {
        Firmware::Bios
    };
    let tree = lsblk::block_tree(runner).await?;
    let in_use = in_use::InUse::read(system)?;
    let live = live_medium::live_disk_names(system, &tree, &in_use)?;
    let mut disks = Vec::new();
    for node in tree.iter().filter(|node| lsblk::is_install_target(node)) {
        if live.contains(&node.name) {
            continue;
        }
        let probes = blkid::probe_disk(runner, node).await?;
        let facts = judge::DiskFacts {
            firmware,
            node,
            probes: &probes,
            in_use: &in_use,
            devices,
        };
        disks.push(disk_view::scanned_disk(&facts));
    }
    disk_view::refuse_shared_ids(&mut disks);
    disk_view::sort_for_listing(&mut disks);
    Ok(Scan { firmware, disks })
}
