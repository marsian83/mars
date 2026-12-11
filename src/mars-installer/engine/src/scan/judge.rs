use mars_install_proto::Availability;
use mars_install_proto::Contents;
use mars_install_proto::Firmware;
use mars_install_proto::Refusal;

use super::beside_view::DiskBeside;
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
    pub(super) read_only: bool,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum SizeRule {
    Enforced,
    Ignored,
}

fn whole_disk_refusal<D: Devices>(facts: &DiskFacts<'_, D>) -> Option<Refusal> {
    disk_own_refusal(facts, SizeRule::Enforced)
        .or_else(|| {
            facts
                .probes
                .partitions
                .iter()
                .find_map(|(node, signature)| {
                    partition_holders_refusal(facts, node)
                        .or_else(|| partition_shape_refusal(node, signature.as_ref()))
                })
        })
        .or_else(|| first_busy_device(facts))
}

pub(super) fn beside_disk<D: Devices>(facts: &DiskFacts<'_, D>) -> DiskBeside {
    let in_use: Vec<(String, Refusal)> = facts
        .probes
        .partitions
        .iter()
        .filter_map(|(node, _)| {
            let why =
                partition_holders_refusal(facts, node).or_else(|| busy_refusal(facts, node))?;
            Some((node.path.clone(), why))
        })
        .collect();
    let refusal = disk_own_refusal(facts, SizeRule::Ignored)
        .or_else(|| {
            facts
                .probes
                .partitions
                .iter()
                .find_map(|(node, signature)| partition_shape_refusal(node, signature.as_ref()))
        })
        .or_else(|| {
            if in_use.is_empty() {
                busy_refusal(facts, facts.node)
            } else {
                None
            }
        });
    DiskBeside { refusal, in_use }
}

fn disk_own_refusal<D: Devices>(facts: &DiskFacts<'_, D>, size: SizeRule) -> Option<Refusal> {
    let disk = facts.node;
    if facts.firmware == Firmware::Bios {
        return Some(Refusal::NotUefi);
    }
    if facts.read_only {
        return Some(Refusal::ReadOnly);
    }
    if size == SizeRule::Enforced && disk.size < MIN_DISK_BYTES {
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
    signature_refusal(&disk.path, facts.probes.disk.as_ref())
}

fn has_usable_sectors(disk: &BlockNode) -> bool {
    units::is_supported_sector(disk.logical_sector)
        && disk.physical_sector.is_power_of_two()
        && disk.physical_sector >= disk.logical_sector
}

fn partition_holders_refusal<D: Devices>(
    facts: &DiskFacts<'_, D>,
    node: &BlockNode,
) -> Option<Refusal> {
    let holders: Vec<&BlockNode> = node.children.iter().collect();
    facts.in_use.refusal_for(node, &holders)
}

fn partition_shape_refusal(node: &BlockNode, signature: Option<&Signature>) -> Option<Refusal> {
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
        .find_map(|node| busy_refusal(facts, node))
}

fn busy_refusal<D: Devices>(facts: &DiskFacts<'_, D>, node: &BlockNode) -> Option<Refusal> {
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
}
