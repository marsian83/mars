use mars_install_proto::Availability;
use mars_install_proto::Contents;
use mars_install_proto::Firmware;
use mars_install_proto::Refusal;

use super::blkid::Probes;
use super::blkid::Signature;
use super::in_use::InUse;
use super::lsblk::BlockNode;
use crate::devices::Devices;
use crate::devices::ExclusiveOpen;
use crate::units;

pub(super) const MIN_DISK_BYTES: u64 = 32 * 1024 * 1024 * 1024;

pub(super) struct DiskFacts<'scan, D> {
    pub(super) firmware: Firmware,
    pub(super) node: &'scan BlockNode,
    pub(super) probes: &'scan Probes<'scan>,
    pub(super) in_use: &'scan InUse,
    pub(super) devices: &'scan D,
}

pub(super) fn whole_disk<D: Devices>(facts: &DiskFacts<'_, D>) -> Availability {
    match whole_disk_refusal(facts) {
        Some(why) => Availability::Refused { why },
        None => Availability::Available,
    }
}

fn whole_disk_refusal<D: Devices>(facts: &DiskFacts<'_, D>) -> Option<Refusal> {
    let disk = facts.node;
    if facts.firmware == Firmware::Bios {
        return Some(Refusal::NotUefi);
    }
    if disk.ro {
        return Some(Refusal::ReadOnly);
    }
    if disk.size < MIN_DISK_BYTES {
        return Some(Refusal::TooSmall {
            need_bytes: MIN_DISK_BYTES,
            have_bytes: disk.size,
        });
    }
    if !has_usable_sectors(disk) || disk.disk_seq.is_none() {
        return Some(Refusal::CantTell {
            what: disk.path.clone(),
        });
    }
    let holders: Vec<&BlockNode> = disk
        .children
        .iter()
        .filter(|child| !child.is_partition())
        .collect();
    if let Some(refusal) = facts.in_use.refusal_for(disk, &holders) {
        return Some(refusal);
    }
    if let Some(refusal) = signature_refusal(&disk.path, facts.probes.disk.as_ref()) {
        return Some(refusal);
    }
    let partition_refusal = facts
        .probes
        .partitions
        .iter()
        .find_map(|(node, signature)| partition_refusal(node, signature.as_ref(), facts.in_use));
    partition_refusal.or_else(|| first_busy_device(facts))
}

fn has_usable_sectors(disk: &BlockNode) -> bool {
    units::is_supported_sector(disk.logical_sector)
        && disk.physical_sector.is_power_of_two()
        && disk.physical_sector >= disk.logical_sector
}

fn partition_refusal(
    node: &BlockNode,
    signature: Option<&Signature>,
    in_use: &InUse,
) -> Option<Refusal> {
    let holders: Vec<&BlockNode> = node.children.iter().collect();
    if let Some(refusal) = in_use.refusal_for(node, &holders) {
        return Some(refusal);
    }
    if node.partn.is_none() || node.start_bytes().is_none() {
        return Some(Refusal::CantTell {
            what: node.path.clone(),
        });
    }
    signature_refusal(&node.path, signature)
}

fn signature_refusal(device: &str, signature: Option<&Signature>) -> Option<Refusal> {
    match signature {
        None => Some(Refusal::CantTell {
            what: device.to_owned(),
        }),
        Some(Signature::Contents(Contents::FirmwareRaidMember)) => Some(Refusal::FirmwareRaid {
            device: device.to_owned(),
        }),
        Some(_) => None,
    }
}

fn first_busy_device<D: Devices>(facts: &DiskFacts<'_, D>) -> Option<Refusal> {
    let partitions = facts.probes.partitions.iter().map(|(node, _)| *node);
    std::iter::once(facts.node)
        .chain(partitions)
        .find_map(|node| {
            let device = node.path.clone();
            match facts
                .devices
                .try_exclusive_open(&node.path, node.device_number)
            {
                ExclusiveOpen::Free => None,
                ExclusiveOpen::Busy => Some(Refusal::Busy { device }),
                ExclusiveOpen::NotThatDevice | ExclusiveOpen::Unreadable => {
                    Some(Refusal::CantTell { what: device })
                }
            }
        })
}
