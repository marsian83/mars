mod beside_view;
mod blkid;
mod device_number;
mod disk_view;
mod in_use;
mod judge;
pub(crate) mod linux_fs;
mod live_medium;
mod lsblk;
mod mount_point;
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
use mars_install_proto::Refusal;

use crate::devices::Devices;
use crate::runner::RunError;
use crate::runner::Runner;
pub use device_number::DeviceNumber;
pub use mount_point::MountCleanupFailed;
pub use power::PowerRefusal;
pub use power::live_power_supplies;
pub use power::mains_power;
pub use scanned_disk::Scan;
pub use scanned_disk::ScannedDisk;
pub use system_view::SystemView;

pub(crate) use beside_view::BesideView;
pub(crate) use linux_fs::estimated_ext_floor;
pub(crate) use linux_fs::read_btrfs_super;
pub(crate) use linux_fs::read_ext_super;
pub(crate) use linux_fs::resize2fs_floor;
pub(crate) use mount_point::unmount;
pub(crate) use mount_point::unmount_if_mounted;
pub(crate) use neighbour::mount_read_only;
pub(crate) use part_kinds::ESP_TYPE;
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
    Ok(scan_for_beside(runner, devices, system).await?.0)
}

pub(crate) async fn scan_for_beside<R: Runner, D: Devices>(
    runner: &R,
    devices: &D,
    system: &SystemView,
) -> Result<(Scan, BesideView), ScanError> {
    let firmware = if system.has_efi() {
        Firmware::Uefi
    } else {
        Firmware::Bios
    };
    let tree = lsblk::block_tree(runner).await?;
    let in_use = in_use::InUse::read(system)?;
    let live = live_medium::live_disk_names(system, &tree, &in_use)?;
    let mut disks = Vec::new();
    let mut beside = BesideView::default();
    for node in tree.iter().filter(|node| lsblk::is_install_target(node)) {
        if live.contains(&node.name) {
            continue;
        }
        let probes = blkid::probe_disk(runner, node).await?;
        let facts = judge::DiskFacts {
            firmware,
            node,
            read_only: node.ro && !system.held_read_only.contains(&node.path),
            probes: &probes,
            in_use: &in_use,
            devices,
        };
        disks.push(disk_view::scanned_disk(&facts));
        beside.record(&node.path, judge::beside_disk(&facts));
    }
    for path in disk_view::refuse_shared_ids(&mut disks) {
        beside.refuse(&path, Refusal::SharedId);
    }
    disk_view::sort_for_listing(&mut disks);
    let scan = Scan {
        firmware,
        secure_boot: system.secure_boot_on(),
        disks,
    };
    Ok((scan, beside))
}
