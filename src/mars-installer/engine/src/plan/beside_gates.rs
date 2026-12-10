use mars_install_proto::Availability;
use mars_install_proto::BesideKind;
use mars_install_proto::BesideOption;
use mars_install_proto::Contents;
use mars_install_proto::Refusal;
use mars_install_proto::Region;
use mars_install_proto::ShrinkFs;

use super::BesideState;
use super::beside_names::name_collision;
use super::beside_state::CheckedShrink;
use crate::scan::DiskSurvey;
use crate::scan::PartFacts;
use crate::scan::PartKind;
use crate::scan::PowerRefusal;
use crate::scan::ScannedDisk;
use crate::scan::Survey;
use crate::scan::TableFacts;
use crate::scan::estimated_ext_floor;
use crate::scan::normalised_id;
use crate::units::MIB;

pub(super) const BOOT_BYTES: u64 = 2048 * MIB;
pub(super) const ROOT_MIN_BYTES: u64 = 30 * 1024 * MIB;
pub(super) const MARS_MIN_BYTES: u64 = BOOT_BYTES + ROOT_MIN_BYTES;
const NEIGHBOUR_KEEPS_MIN: u64 = 10 * 1024 * MIB;
const BTRFS_MARGIN_PERCENT: u64 = 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ShrinkFacts {
    pub(super) fs: ShrinkFs,
    pub(super) min_keep: u64,
    pub(super) max_keep: u64,
    pub(super) needs_check: bool,
    pub(super) checked_superblock: Option<String>,
    pub(super) fs_block_bytes: u64,
    pub(super) region_end: u64,
}

pub(super) fn round_up_mib(bytes: u64) -> u64 {
    bytes.div_ceil(MIB) * MIB
}

fn below_mib(bytes: u64) -> u64 {
    round_down_mib(bytes.saturating_sub(1))
}

pub(super) fn round_down_mib(bytes: u64) -> u64 {
    bytes / MIB * MIB
}

fn cant_tell(what: &str) -> Refusal {
    Refusal::CantTell {
        what: what.to_owned(),
    }
}

pub(super) fn disk_refusal(
    disk: &ScannedDisk,
    ds: &DiskSurvey,
    survey: &Survey,
) -> Option<Refusal> {
    table_refusal(disk, ds)
        .or_else(|| survey.beside.refusal(&disk.view.path, None))
        .or_else(|| shared_id_refusal(ds, survey))
        .or_else(|| bitlocker_refusal(ds))
        .or_else(|| dynamic_refusal(ds))
        .or_else(|| xbootldr_refusal(ds))
        .or_else(|| windows_refusal(ds))
        .or_else(|| linux_refusal(ds))
        .or_else(|| (!survey.nvram_ok).then_some(Refusal::NvramNotWritable))
        .or_else(|| name_collision(survey).then_some(Refusal::NameCollision))
}

fn table_refusal(disk: &ScannedDisk, ds: &DiskSurvey) -> Option<Refusal> {
    match ds.table {
        TableFacts::Gpt { hybrid: false } => None,
        TableFacts::Gpt { hybrid: true } => Some(Refusal::HybridMbr),
        TableFacts::Damaged => Some(Refusal::DamagedGpt),
        TableFacts::Mbr => Some(Refusal::MbrTable),
        TableFacts::Nothing => Some(Refusal::NoTable),
        TableFacts::Unreadable => Some(cant_tell(&disk.view.path)),
    }
}

fn shared_id_refusal(ds: &DiskSurvey, survey: &Survey) -> Option<Refusal> {
    let partuuid_repeats = ds.parts.iter().any(|part| {
        let id = normalised_id(&part.partuuid);
        survey
            .disks
            .iter()
            .flat_map(|disk| &disk.parts)
            .filter(|other| normalised_id(&other.partuuid) == id)
            .count()
            > 1
    });
    let disk_guid_repeats = survey
        .disks
        .iter()
        .filter(|other| other.disk_guid == ds.disk_guid)
        .count()
        > 1;
    (partuuid_repeats || disk_guid_repeats).then_some(Refusal::SharedId)
}

fn bitlocker_refusal(ds: &DiskSurvey) -> Option<Refusal> {
    ds.parts
        .iter()
        .find(|part| part.contents == Contents::BitLocker)
        .map(|part| Refusal::Bitlocker {
            device: part.path.clone(),
        })
}

fn dynamic_refusal(ds: &DiskSurvey) -> Option<Refusal> {
    ds.parts
        .iter()
        .any(|part| part.kind == PartKind::Dynamic)
        .then_some(Refusal::DynamicDisk)
}

fn xbootldr_refusal(ds: &DiskSurvey) -> Option<Refusal> {
    ds.parts
        .iter()
        .find(|part| part.kind == PartKind::Xbootldr && part.name != crate::scan::MARS_BOOT_NAME)
        .map(|part| Refusal::ForeignXbootldr {
            device: part.path.clone(),
        })
}

fn windows_refusal(ds: &DiskSurvey) -> Option<Refusal> {
    ds.parts
        .iter()
        .find_map(|part| part.ntfs.as_ref()?.refusal(&part.path))
}

fn linux_refusal(ds: &DiskSurvey) -> Option<Refusal> {
    ds.parts
        .iter()
        .find_map(part_unclean)
        .or_else(|| hibernate_location_refusal(ds))
}

fn part_unclean(part: &PartFacts) -> Option<Refusal> {
    let device = part.path.clone();
    if part.contents == (Contents::Swap { hibernated: true }) {
        return Some(Refusal::LinuxHibernated { device });
    }
    if let Some(root) = &part.root {
        if root.left_mounted {
            return Some(cant_tell(&device));
        }
        if root.swap_file_hibernated {
            return Some(Refusal::LinuxHibernated { device });
        }
        if root.swap_file_unreadable {
            return Some(cant_tell(&device));
        }
    }
    match (&part.ext, &part.btrfs, part.xfs_clean) {
        (Some(Err(refusal)), _, _) | (_, Some(Err(refusal)), _) => Some(refusal.clone()),
        (Some(Ok(ext)), _, _) if !ext.clean || ext.needs_recovery => {
            Some(Refusal::LinuxUnclean { device })
        }
        (_, Some(Ok(btrfs)), _) if btrfs.log_root != 0 => Some(Refusal::LinuxUnclean { device }),
        (_, _, Some(None)) => Some(cant_tell(&device)),
        (_, _, Some(Some(false))) => Some(Refusal::LinuxUnclean { device }),
        _ => None,
    }
}

fn hibernate_location_refusal(ds: &DiskSurvey) -> Option<Refusal> {
    if !ds.hibernate_location_set {
        return None;
    }
    ds.parts
        .iter()
        .find(|part| is_linux_filesystem(part))
        .map(|part| Refusal::LinuxHibernated {
            device: part.path.clone(),
        })
}

pub(super) fn is_linux_filesystem(part: &PartFacts) -> bool {
    matches!(
        &part.contents,
        Contents::Filesystem { fs, .. }
            if matches!(fs.as_str(), "ext2" | "ext3" | "ext4" | "btrfs" | "xfs" | "f2fs")
    )
}

pub(super) fn is_linux_anything(part: &PartFacts) -> bool {
    is_linux_filesystem(part)
        || matches!(
            part.contents,
            Contents::Luks | Contents::LvmMember | Contents::RaidMember | Contents::Swap { .. }
        )
        || matches!(
            part.kind,
            PartKind::LinuxSwap | PartKind::LinuxRaid | PartKind::LinuxLvm | PartKind::LinuxLuks
        )
}

pub(super) fn free_space_refusal(region: Region) -> Option<Refusal> {
    (region.size_bytes < MARS_MIN_BYTES).then_some(Refusal::NoRoom {
        need_bytes: MARS_MIN_BYTES,
        have_bytes: region.size_bytes,
    })
}

pub(super) fn shrink_candidate(part: &PartFacts) -> bool {
    match &part.contents {
        Contents::Filesystem { fs, .. } => match fs.as_str() {
            "ntfs" => part.kind == PartKind::WindowsData,
            "ext2" | "ext3" | "ext4" | "btrfs" | "xfs" | "f2fs" => true,
            _ => false,
        },
        Contents::Luks | Contents::LvmMember => true,
        _ => false,
    }
}

pub(super) fn shrink_judgement(
    disk: &ScannedDisk,
    ds: &DiskSurvey,
    survey: &Survey,
    state: &BesideState,
    number: u32,
) -> Result<ShrinkFacts, Refusal> {
    let part = ds.part(number).ok_or_else(|| cant_tell(&disk.view.path))?;
    if let Some(why) = survey.beside.in_use_refusal(&disk.view.path, &part.path) {
        return Err(why);
    }
    match survey.power {
        Ok(()) => {}
        Err(PowerRefusal::NoCharger | PowerRefusal::BatteryLow { .. }) => {
            return Err(Refusal::OnBattery);
        }
        Err(PowerRefusal::Unreadable(_)) => return Err(cant_tell("power supply")),
    }
    let fs = match &part.contents {
        Contents::Filesystem { fs, .. } => fs.as_str(),
        Contents::Luks => return Err(Refusal::CantShrinkEncrypted),
        Contents::LvmMember => return Err(Refusal::CantShrinkLvm),
        _ => return Err(cant_tell(&part.path)),
    };
    let floor = floor_of(disk, survey, state, part, fs)?;
    let room_end = room_end(ds, part);
    bounds(part, floor, room_end)
}

struct Floor {
    fs: ShrinkFs,
    bytes: u64,
    needs_check: bool,
    superblock: Option<String>,
    block_bytes: u64,
}

fn floor_of(
    disk: &ScannedDisk,
    survey: &Survey,
    state: &BesideState,
    part: &PartFacts,
    fs: &str,
) -> Result<Floor, Refusal> {
    let with_check = |fs, bytes, hash: &str, block_bytes| {
        let checked = state.recall(&disk.view.id.0, part.number);
        floor_from_check(fs, bytes, hash, block_bytes, checked)
    };
    if part.root.as_ref().is_some_and(|root| root.swap_file_listed) && fs != "ntfs" {
        return Err(cant_tell("a swap file inside the filesystem"));
    }
    match fs {
        "ntfs" => {
            let resize = part
                .ntfs
                .and_then(|facts| facts.resize)
                .ok_or_else(|| cant_tell(&part.path))?;
            Ok(Floor {
                fs: ShrinkFs::Ntfs,
                bytes: resize.min_bytes,
                needs_check: false,
                superblock: None,
                block_bytes: 1,
            })
        }
        "ext2" | "ext3" | "ext4" => {
            let ext = part.ext.clone().ok_or_else(|| cant_tell(&part.path))??;
            Ok(with_check(
                ShrinkFs::Ext4,
                estimated_ext_floor(&ext),
                ext.sha256.as_str(),
                ext.block_bytes,
            ))
        }
        "btrfs" => {
            let btrfs = part.btrfs.clone().ok_or_else(|| cant_tell(&part.path))??;
            if btrfs.num_devices != 1 {
                return Err(Refusal::BtrfsMultiDevice);
            }
            if survey.btrfs_fsids.get(&btrfs.fsid).copied().unwrap_or(0) > 1 {
                return Err(Refusal::BtrfsDuplicateFsid);
            }
            let provisional = btrfs.bytes_used + btrfs.bytes_used * BTRFS_MARGIN_PERCENT / 100;
            Ok(with_check(
                ShrinkFs::Btrfs,
                provisional,
                btrfs.sha256.as_str(),
                4096,
            ))
        }
        other => Err(Refusal::CantShrinkFs {
            fs: other.to_owned(),
        }),
    }
}

fn floor_from_check(
    fs: ShrinkFs,
    provisional: u64,
    superblock: &str,
    block_bytes: u64,
    checked: Option<CheckedShrink>,
) -> Floor {
    match checked {
        Some(checked) if checked.superblock == superblock => Floor {
            fs,
            bytes: checked.floor_bytes,
            needs_check: false,
            superblock: Some(superblock.to_owned()),
            block_bytes,
        },
        _ => Floor {
            fs,
            bytes: provisional,
            needs_check: true,
            superblock: None,
            block_bytes,
        },
    }
}

fn room_end(ds: &DiskSurvey, part: &PartFacts) -> u64 {
    let next_start = ds
        .parts
        .iter()
        .map(|other| other.start_bytes)
        .filter(|start| *start > part.start_bytes)
        .min();
    round_down_mib(next_start.unwrap_or(ds.last_usable_end))
}

fn bounds(part: &PartFacts, floor: Floor, room_end: u64) -> Result<ShrinkFacts, Refusal> {
    if !part.start_bytes.is_multiple_of(MIB) {
        return Err(Refusal::UnalignedStart {
            device: part.path.clone(),
        });
    }
    let keeps_margin = NEIGHBOUR_KEEPS_MIN.max(part.size_bytes / 10);
    let min_keep = round_up_mib(floor.bytes + keeps_margin);
    let room = room_end.saturating_sub(part.start_bytes);
    let max_keep =
        round_down_mib(room.saturating_sub(MARS_MIN_BYTES)).min(below_mib(part.size_bytes));
    if max_keep < min_keep {
        return Err(Refusal::NoRoom {
            need_bytes: min_keep + MARS_MIN_BYTES,
            have_bytes: room,
        });
    }
    Ok(ShrinkFacts {
        fs: floor.fs,
        min_keep,
        max_keep,
        needs_check: floor.needs_check,
        checked_superblock: floor.superblock,
        fs_block_bytes: floor.block_bytes,
        region_end: room_end,
    })
}

pub(crate) fn options_for(
    disk: &ScannedDisk,
    ds: &DiskSurvey,
    survey: &Survey,
    state: &BesideState,
) -> Vec<BesideOption> {
    let disk_wide = disk_refusal(disk, ds, survey);
    let availability = |own: Option<Refusal>| match disk_wide.clone().or(own) {
        Some(why) => Availability::Refused { why },
        None => Availability::Available,
    };
    let mut options: Vec<BesideOption> = ds
        .regions
        .iter()
        .map(|region| BesideOption {
            kind: BesideKind::FreeSpace { region: *region },
            availability: availability(free_space_refusal(*region)),
        })
        .collect();
    for part in ds.parts.iter().filter(|part| shrink_candidate(part)) {
        let judged = shrink_judgement(disk, ds, survey, state, part.number);
        let (min_keep, max_keep, needs_check) = judged.as_ref().map_or((0, 0, false), |facts| {
            (facts.min_keep, facts.max_keep, facts.needs_check)
        });
        options.push(BesideOption {
            kind: BesideKind::Shrink {
                partition: part.number,
                min_keep_bytes: min_keep,
                max_keep_bytes: max_keep,
                needs_check,
            },
            availability: availability(judged.err()),
        });
    }
    options
}
