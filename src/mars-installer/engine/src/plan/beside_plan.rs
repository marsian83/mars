use mars_install_proto::BesidePlan;
use mars_install_proto::BootPlace;
use mars_install_proto::PartitionRole;
use mars_install_proto::Plan;
use mars_install_proto::PlanBody;
use mars_install_proto::PlanKind;
use mars_install_proto::PlannedPartition;
use mars_install_proto::PlannedShrink;
use mars_install_proto::Region;
use mars_install_proto::ShrinkFs;
use mars_install_proto::TypedWord;
use uuid::Uuid;

use super::BesideState;
use super::Fingerprint;
use super::PartitionExtent;
use super::TableSeen;
use super::beside_gates::BOOT_BYTES;
use super::beside_gates::ROOT_MIN_BYTES;
use super::beside_gates::disk_refusal;
use super::beside_gates::is_linux_anything;
use super::beside_gates::round_down_mib;
use super::beside_gates::round_up_mib;
use super::beside_gates::shrink_judgement;
use super::beside_names::numbers_named;
use super::digest_of;
use super::whole_disk::ESP_NAME;
use super::whole_disk::ESP_TYPE;
use super::whole_disk::ROOT_X86_64_TYPE;
use super::whole_disk::check_same_disk;
use super::whole_disk::random_volume_id;
use crate::journal::RootName;
use crate::scan::DiskSurvey;
use crate::scan::MARS_BOOT_NAME;
use crate::scan::PartKind;
use crate::scan::ScannedDisk;
use crate::scan::Survey;
use crate::scan::XBOOTLDR_TYPE;
use crate::scan::normalised_id;
use crate::state::PlanRefusal;

const MAX_GPT_ENTRIES: u32 = 128;

pub(crate) struct Chosen {
    pub(crate) region: Region,
    pub(crate) shrink: Option<PlannedShrink>,
}

pub(crate) fn judge_choice(
    disk: &ScannedDisk,
    ds: &DiskSurvey,
    survey: &Survey,
    state: &BesideState,
    kind: &PlanKind,
) -> Result<Chosen, PlanRefusal> {
    if let Some(why) = disk_refusal(disk, ds, survey) {
        return Err(PlanRefusal::Refused(why));
    }
    match *kind {
        PlanKind::Whole => Err(PlanRefusal::NotOffered),
        PlanKind::FreeSpace { region } => {
            let region = ds
                .regions
                .iter()
                .find(|offered| **offered == region)
                .ok_or(PlanRefusal::NotOffered)?;
            if let Some(why) = super::beside_gates::free_space_refusal(*region) {
                return Err(PlanRefusal::Refused(why));
            }
            Ok(Chosen {
                region: *region,
                shrink: None,
            })
        }
        PlanKind::Shrink {
            partition,
            keeps_bytes,
        } => judge_shrink(disk, ds, survey, state, partition, keeps_bytes),
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate input of one call and no subset of them is passed around together"
)]
fn judge_shrink(
    disk: &ScannedDisk,
    ds: &DiskSurvey,
    survey: &Survey,
    state: &BesideState,
    partition: u32,
    keeps_bytes: u64,
) -> Result<Chosen, PlanRefusal> {
    let facts =
        shrink_judgement(disk, ds, survey, state, partition).map_err(PlanRefusal::Refused)?;
    if facts.needs_check {
        let stale = state.recall(&disk.view.id.0, partition).is_some();
        return Err(PlanRefusal::Refused(if stale {
            mars_install_proto::Refusal::ShrinkCheckStale
        } else {
            mars_install_proto::Refusal::ShrinkNotChecked
        }));
    }
    if keeps_bytes < facts.min_keep || keeps_bytes > facts.max_keep {
        return Err(PlanRefusal::NotOffered);
    }
    let part = ds.part(partition).ok_or(PlanRefusal::NotOffered)?;
    let new_size = round_up_mib(keeps_bytes);
    let new_fs = match facts.fs {
        ShrinkFs::Ntfs => keeps_bytes,
        ShrinkFs::Ext4 | ShrinkFs::Btrfs => {
            keeps_bytes / facts.fs_block_bytes * facts.fs_block_bytes
        }
    };
    let region_start = part.start_bytes + new_size;
    Ok(Chosen {
        region: Region {
            start_bytes: region_start,
            size_bytes: facts.region_end - region_start,
        },
        shrink: Some(PlannedShrink {
            partition,
            partuuid: part.partuuid.clone(),
            path: part.path.clone(),
            fs: facts.fs,
            start_bytes: part.start_bytes,
            old_size_bytes: part.size_bytes,
            new_fs_bytes: new_fs,
            new_size_bytes: new_size,
            checked_superblock: facts.checked_superblock,
        }),
    })
}

pub(crate) fn boot_place(ds: &DiskSurvey) -> BootPlace {
    let esps = ds
        .parts
        .iter()
        .filter(|part| part.kind == PartKind::Esp)
        .count();
    let alone = !ds.parts.iter().any(is_linux_anything)
        && !ds.parts.iter().any(|part| part.kind == PartKind::Xbootldr);
    match &ds.windows_esp {
        Some(esp) if esp.shareable && alone && esps == 1 => BootPlace::WindowsEsp {
            partuuid: esp.partuuid.clone(),
            path: esp.path.clone(),
        },
        _ => BootPlace::OwnEsp,
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate input of one call and no subset of them is passed around together"
)]
pub(crate) fn plan_beside(
    disk: &ScannedDisk,
    ds: &DiskSurvey,
    survey: &Survey,
    state: &BesideState,
    fingerprint: &Fingerprint,
    request: (&PlanKind, bool),
) -> Result<Plan, PlanRefusal> {
    let (kind, encrypt) = request;
    check_same_disk(disk, fingerprint).map_err(|_| PlanRefusal::DiskChanged)?;
    if !table_matches(ds, fingerprint) {
        return Err(PlanRefusal::DiskChanged);
    }
    let chosen = judge_choice(disk, ds, survey, state, kind)?;
    let boot = boot_place(ds);
    let partitions = layout(ds, survey, &disk.view.path, chosen.region, &boot)?;
    let view = &disk.view;
    let body = PlanBody {
        disk: view.id.clone(),
        path: view.path.clone(),
        model: view.model.clone(),
        size_bytes: view.size_bytes,
        typed_word: chosen.shrink.is_some().then_some(TypedWord::Shrink),
        encrypt,
        partitions,
        esp_volume_id: fresh_volume_id(survey),
        luks_uuid: encrypt.then(|| fresh_uuid(survey)),
        signature: view.signature.clone(),
        lost: Vec::new(),
        beside: Some(BesidePlan {
            boot,
            shrink: chosen.shrink,
            neighbours: ds
                .neighbours
                .iter()
                .map(|(_, system)| system.clone())
                .collect(),
            kept: view.partitions.clone(),
        }),
    };
    let digest = digest_of(&body, fingerprint);
    Ok(Plan { body, digest })
}

fn table_matches(ds: &DiskSurvey, fingerprint: &Fingerprint) -> bool {
    let TableSeen::Gpt { partitions } = &fingerprint.table else {
        return false;
    };
    let mut seen: Vec<PartitionExtent> = partitions.clone();
    seen.sort();
    let mut read: Vec<PartitionExtent> = ds
        .parts
        .iter()
        .map(|part| PartitionExtent {
            number: part.number,
            start_bytes: part.start_bytes,
            size_bytes: part.size_bytes,
        })
        .collect();
    read.sort();
    seen == read
}

fn layout(
    ds: &DiskSurvey,
    survey: &Survey,
    disk_path: &str,
    region: Region,
    boot: &BootPlace,
) -> Result<Vec<PlannedPartition>, PlanRefusal> {
    let root_start = region.start_bytes + BOOT_BYTES;
    let root_end = round_down_mib(region.start_bytes + region.size_bytes);
    let root_bytes = root_end.saturating_sub(root_start);
    if root_bytes < ROOT_MIN_BYTES {
        return Err(PlanRefusal::Refused(mars_install_proto::Refusal::NoRoom {
            need_bytes: BOOT_BYTES + ROOT_MIN_BYTES,
            have_bytes: region.size_bytes,
        }));
    }
    let named = numbers_named(survey, disk_path);
    let highest = ds.parts.iter().map(|part| part.number).max().unwrap_or(0);
    let mut numbers = (highest + 1..).filter(|number| !named.contains(number));
    let (Some(boot_number), Some(root_number)) = (numbers.next(), numbers.next()) else {
        return Err(PlanRefusal::DiskChanged);
    };
    if root_number > MAX_GPT_ENTRIES {
        return Err(PlanRefusal::Refused(mars_install_proto::Refusal::NoRoom {
            need_bytes: BOOT_BYTES + ROOT_MIN_BYTES,
            have_bytes: 0,
        }));
    }
    let (role, type_guid, name) = match boot {
        BootPlace::OwnEsp => (PartitionRole::Esp, ESP_TYPE, ESP_NAME),
        BootPlace::WindowsEsp { .. } => (PartitionRole::Xbootldr, XBOOTLDR_TYPE, MARS_BOOT_NAME),
    };
    Ok(vec![
        PlannedPartition {
            number: boot_number,
            role,
            start_bytes: region.start_bytes,
            size_bytes: BOOT_BYTES,
            type_guid: type_guid.to_owned(),
            name: name.to_owned(),
            partuuid: fresh_uuid(survey),
            no_auto: false,
        },
        PlannedPartition {
            number: root_number,
            role: PartitionRole::Root,
            start_bytes: root_start,
            size_bytes: root_bytes,
            type_guid: ROOT_X86_64_TYPE.to_owned(),
            name: RootName::Installing.as_str().to_owned(),
            partuuid: fresh_uuid(survey),
            no_auto: true,
        },
    ])
}

fn fresh_uuid(survey: &Survey) -> String {
    loop {
        let candidate = Uuid::new_v4().to_string();
        if !survey.seen_ids.contains(&normalised_id(&candidate)) {
            return candidate;
        }
    }
}

fn fresh_volume_id(survey: &Survey) -> String {
    loop {
        let candidate = format!("{:08x}", random_volume_id());
        if !survey.seen_ids.contains(&normalised_id(&candidate)) {
            return candidate;
        }
    }
}
