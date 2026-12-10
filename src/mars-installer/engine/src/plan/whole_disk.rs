use mars_install_proto::Availability;
use mars_install_proto::Disk;
use mars_install_proto::PartitionRole;
use mars_install_proto::Plan;
use mars_install_proto::PlanBody;
use mars_install_proto::PlannedPartition;
use mars_install_proto::Refusal;
use mars_install_proto::TypedWord;
use serde::Serialize;
use sha2::Digest;
use sha2::Sha256;
use uuid::Uuid;

use super::Fingerprint;
use super::PartitionExtent;
use super::TableSeen;
use crate::journal::RootName;
use crate::scan::ScannedDisk;
use crate::units;
use crate::units::MIB;

pub(super) const ESP_BYTES: u64 = 2048 * MIB;
const FIRST_PARTITION_AT: u64 = MIB;
const GPT_ENTRIES_BYTES: u64 = 16 * 1024;
const LAST_MBR_PRIMARY: u32 = 4;
pub(super) const ESP_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
pub(super) const ROOT_X86_64_TYPE: &str = "4f68bce3-e8cd-4db1-96e7-fbcaf984b709";
pub(super) const ESP_NAME: &str = "mars-efi";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error("this disk can't take a whole-disk install")]
    Refused(Refusal),
    #[error("the disk opened is not the one scanned, or it changed")]
    Mismatch,
    #[error("the kernel's partitions differ from the table on the disk")]
    StaleKernelView,
    #[error("the disk has no room for the layout")]
    NoRoom,
}

pub fn plan_whole_disk(
    scanned: &ScannedDisk,
    fingerprint: &Fingerprint,
    encrypt: bool,
) -> Result<Plan, PlanError> {
    let disk = &scanned.view;
    if let Availability::Refused { why } = &disk.whole {
        return Err(PlanError::Refused(why.clone()));
    }
    check_same_disk(scanned, fingerprint)?;
    let blank = disk.partitions.is_empty() && disk.signature.is_none();
    let body = PlanBody {
        disk: disk.id.clone(),
        path: disk.path.clone(),
        model: disk.model.clone(),
        size_bytes: disk.size_bytes,
        typed_word: (!blank).then_some(TypedWord::Erase),
        encrypt,
        partitions: partitions(fingerprint).ok_or(PlanError::NoRoom)?,
        esp_volume_id: format!("{:08x}", random_volume_id()),
        luks_uuid: encrypt.then(|| Uuid::new_v4().to_string()),
        signature: disk.signature.clone(),
        lost: disk.partitions.clone(),
        beside: None,
    };
    let digest = digest_of(&body, fingerprint);
    Ok(Plan { body, digest })
}

pub(super) fn check_same_disk(
    scanned: &ScannedDisk,
    fingerprint: &Fingerprint,
) -> Result<(), PlanError> {
    let disk = &scanned.view;
    let same_disk = fingerprint.device_number == scanned.device_number
        && Some(fingerprint.disk_seq) == disk.sequence
        && fingerprint.size_bytes == disk.size_bytes
        && fingerprint.logical_sector_bytes == disk.logical_sector_bytes
        && fingerprint.physical_sector_bytes == disk.physical_sector_bytes;
    if !same_disk {
        return Err(PlanError::Mismatch);
    }
    if !kernel_sees_the_table(disk, &fingerprint.table) {
        return Err(PlanError::StaleKernelView);
    }
    Ok(())
}

fn kernel_sees_the_table(disk: &Disk, table: &TableSeen) -> bool {
    let Some(in_kernel) = kernel_extents(disk) else {
        return false;
    };
    match table {
        TableSeen::Gpt { partitions } => sorted(partitions.clone()) == in_kernel,
        TableSeen::Mbr {
            primaries,
            extended,
        } => {
            let kernel_primaries: Vec<PartitionExtent> = in_kernel
                .into_iter()
                .filter(|extent| extent.number <= LAST_MBR_PRIMARY)
                .filter(|extent| !extended.contains(&extent.number))
                .collect();
            sorted(primaries.clone()) == kernel_primaries
        }
        TableSeen::Nothing => in_kernel.is_empty(),
        TableSeen::DamagedGpt => true,
    }
}

fn kernel_extents(disk: &Disk) -> Option<Vec<PartitionExtent>> {
    let extents = disk.partitions.iter().map(|partition| {
        Some(PartitionExtent {
            number: partition.number?,
            start_bytes: partition.start_bytes,
            size_bytes: partition.size_bytes,
        })
    });
    extents.collect::<Option<Vec<_>>>().map(sorted)
}

fn sorted(mut extents: Vec<PartitionExtent>) -> Vec<PartitionExtent> {
    extents.sort();
    extents
}

fn partitions(fingerprint: &Fingerprint) -> Option<Vec<PlannedPartition>> {
    let root_start = FIRST_PARTITION_AT + ESP_BYTES;
    let root_end = last_usable_byte_end(fingerprint)? / MIB * MIB;
    let root_bytes = root_end
        .checked_sub(root_start)
        .filter(|bytes| *bytes > 0)?;
    Some(vec![
        PlannedPartition {
            number: 1,
            role: PartitionRole::Esp,
            start_bytes: FIRST_PARTITION_AT,
            size_bytes: ESP_BYTES,
            type_guid: ESP_TYPE.to_owned(),
            name: ESP_NAME.to_owned(),
            partuuid: Uuid::new_v4().to_string(),
            no_auto: false,
        },
        PlannedPartition {
            number: 2,
            role: PartitionRole::Root,
            start_bytes: root_start,
            size_bytes: root_bytes,
            type_guid: ROOT_X86_64_TYPE.to_owned(),
            name: RootName::Installing.as_str().to_owned(),
            partuuid: Uuid::new_v4().to_string(),
            no_auto: true,
        },
    ])
}

pub(super) fn last_usable_byte_end(fingerprint: &Fingerprint) -> Option<u64> {
    let sector = fingerprint.logical_sector_bytes;
    if !units::is_supported_sector(sector) {
        return None;
    }
    let total_sectors = fingerprint.size_bytes / sector;
    let backup_header_and_entries = 1 + GPT_ENTRIES_BYTES.div_ceil(sector);
    total_sectors
        .checked_sub(backup_header_and_entries)?
        .checked_mul(sector)
}

pub(super) fn random_volume_id() -> u32 {
    let bytes = Uuid::new_v4().into_bytes();
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

#[derive(Serialize)]
struct Digested<'plan> {
    body: &'plan PlanBody,
    fingerprint: &'plan Fingerprint,
}

pub(crate) fn digest_of(body: &PlanBody, fingerprint: &Fingerprint) -> String {
    let canonical = serde_json::to_vec(&Digested { body, fingerprint })
        .expect("a plan and a fingerprint hold only strings, numbers and bools");
    units::hex(&Sha256::digest(&canonical))
}
