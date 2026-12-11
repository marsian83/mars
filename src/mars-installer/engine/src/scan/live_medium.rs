use std::collections::HashSet;

use super::ScanError;
use super::SystemView;
use super::in_use::InUse;
use super::lsblk::BlockNode;

const BOOT_MOUNT: &str = "/run/archiso/bootmnt";
const ISO_FILE_MOUNT: &str = "/run/archiso/img_dev";

struct MediumArguments<'cmdline> {
    uuid: Option<&'cmdline str>,
    label: Option<&'cmdline str>,
    devices: Vec<String>,
}

pub(super) fn live_disk_names(
    system: &SystemView,
    tree: &[BlockNode],
    in_use: &InUse,
) -> Result<HashSet<String>, ScanError> {
    let cmdline = system.read_proc_if_present("cmdline")?.unwrap_or_default();
    let named = medium_arguments(&cmdline, system);
    let is_medium = |node: &BlockNode| {
        in_use.is_mounted_at(node, BOOT_MOUNT)
            || in_use.is_mounted_at(node, ISO_FILE_MOUNT)
            || (named.uuid.is_some() && node.uuid.as_deref() == named.uuid)
            || (named.label.is_some() && node.label.as_deref() == named.label)
            || named
                .devices
                .iter()
                .any(|device| *device == node.path || *device == node.kernel_path())
    };
    let live = tree
        .iter()
        .filter(|disk| is_medium(disk) || disk.descendants().any(is_medium))
        .map(|disk| disk.name.clone());
    Ok(live.collect())
}

fn medium_arguments<'cmdline>(
    cmdline: &'cmdline str,
    system: &SystemView,
) -> MediumArguments<'cmdline> {
    let value_of = |name: &str| {
        cmdline
            .split_whitespace()
            .find_map(|argument| argument.strip_prefix(name))
    };
    let devices = ["archisodevice=", "img_dev="]
        .iter()
        .filter_map(|name| value_of(name))
        .filter_map(|device| system.resolve_device(device))
        .collect();
    MediumArguments {
        uuid: value_of("archisosearchuuid="),
        label: value_of("archisolabel="),
        devices,
    }
}
