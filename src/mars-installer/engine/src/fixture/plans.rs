use mars_install_proto::Availability;
use mars_install_proto::BesideKind;
use mars_install_proto::BesidePlan;
use mars_install_proto::BootPlace;
use mars_install_proto::Disk;
use mars_install_proto::Machine;
use mars_install_proto::PartitionRole;
use mars_install_proto::Plan;
use mars_install_proto::PlanBody;
use mars_install_proto::PlanKind;
use mars_install_proto::PlannedPartition;
use mars_install_proto::PlannedShrink;
use mars_install_proto::Refusal;
use mars_install_proto::Region;
use mars_install_proto::ShrinkFs;
use mars_install_proto::TypedWord;
use sha2::Digest;
use sha2::Sha256;
use uuid::Uuid;

use crate::plan::Fingerprint;
use crate::plan::PartitionExtent;
use crate::plan::PlanError;
use crate::plan::TableSeen;
use crate::plan::plan_whole_disk;
use crate::scan::DeviceNumber;
use crate::scan::ScannedDisk;
use crate::state::PlanRefusal;
use crate::state::PlanRequest;
use crate::state::ShrinkBounds;
use crate::units;
use crate::units::MIB;

const FIXTURE_DISK_MAJOR: u32 = 259;
const BOOT_BYTES: u64 = 2048 * MIB;
const BACKUP_GPT_BYTES: u64 = MIB;
const XBOOTLDR_TYPE: &str = "bc13c2ff-59e6-4262-a352-b275fd6f7172";
const ROOT_X86_64_TYPE: &str = "4f68bce3-e8cd-4db1-96e7-fbcaf984b709";
const XBOOTLDR_NAME: &str = "mars-boot";
const ROOT_NAME_WHILE_INSTALLING: &str = "mars-installing";

pub(super) fn plan_for(machine: &Machine, request: &PlanRequest) -> Result<Plan, PlanRefusal> {
    let (index, disk) = machine
        .disks
        .iter()
        .enumerate()
        .find(|(_, disk)| disk.id == request.disk && disk.sequence == Some(request.sequence))
        .ok_or(PlanRefusal::DiskGone)?;
    match request.kind {
        PlanKind::Whole => whole(index, disk, request.encrypt),
        PlanKind::Shrink {
            partition,
            keeps_bytes,
        } => shrink(disk, partition, keeps_bytes, request.encrypt),
        PlanKind::FreeSpace { region } => free_space(disk, region, request.encrypt),
    }
}

fn whole(index: usize, disk: &Disk, encrypt: bool) -> Result<Plan, PlanRefusal> {
    let device_number = DeviceNumber {
        major: FIXTURE_DISK_MAJOR,
        minor: u32::try_from(index).map_err(|_| PlanRefusal::CantRead)?,
    };
    let scanned = ScannedDisk {
        view: disk.clone(),
        device_number,
    };
    let partitions = disk
        .partitions
        .iter()
        .map(|partition| {
            Some(PartitionExtent {
                number: partition.number?,
                start_bytes: partition.start_bytes,
                size_bytes: partition.size_bytes,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or(PlanRefusal::CantRead)?;
    let fingerprint = Fingerprint {
        device_number,
        disk_seq: disk.sequence.ok_or(PlanRefusal::DiskChanged)?,
        size_bytes: disk.size_bytes,
        logical_sector_bytes: disk.logical_sector_bytes,
        physical_sector_bytes: disk.physical_sector_bytes,
        table: TableSeen::Gpt { partitions },
        table_sha256: units::hex(&Sha256::digest(disk.id.0.as_bytes())),
    };
    plan_whole_disk(&scanned, &fingerprint, encrypt).map_err(|error| match error {
        PlanError::Refused(why) => PlanRefusal::Refused(why),
        PlanError::Mismatch => PlanRefusal::DiskChanged,
        PlanError::StaleKernelView | PlanError::NoRoom => PlanRefusal::CantRead,
    })
}

fn shrink(disk: &Disk, number: u32, keeps_bytes: u64, encrypt: bool) -> Result<Plan, PlanRefusal> {
    let bounds = shrink_bounds(disk, number)?;
    let shrunk = disk
        .partitions
        .iter()
        .find(|partition| partition.number == Some(number))
        .ok_or(PlanRefusal::DiskChanged)?;
    if !(bounds.min_keep_bytes..=bounds.max_keep_bytes).contains(&keeps_bytes) {
        return Err(PlanRefusal::Refused(Refusal::NoRoom {
            need_bytes: shrunk.size_bytes.saturating_sub(bounds.max_keep_bytes),
            have_bytes: shrunk.size_bytes.saturating_sub(keeps_bytes),
        }));
    }
    let start = (shrunk.start_bytes + keeps_bytes).next_multiple_of(MIB);
    let end = room_end(disk, shrunk.start_bytes);
    let partitions = new_partitions(disk, start, end)?;
    let planned = PlannedShrink {
        partition: number,
        partuuid: Uuid::new_v4().to_string(),
        path: shrunk.path.clone(),
        fs: ShrinkFs::Ntfs,
        start_bytes: shrunk.start_bytes,
        old_size_bytes: shrunk.size_bytes,
        new_fs_bytes: keeps_bytes,
        new_size_bytes: start - shrunk.start_bytes,
        checked_superblock: None,
    };
    Ok(sealed(beside_body(
        disk,
        encrypt,
        partitions,
        Some(planned),
    )))
}

fn free_space(disk: &Disk, region: Region, encrypt: bool) -> Result<Plan, PlanRefusal> {
    let offered = disk.beside.iter().any(|option| {
        option.kind == BesideKind::FreeSpace { region }
            && option.availability == Availability::Available
    });
    if !offered {
        return Err(PlanRefusal::NotOffered);
    }
    let start = region.start_bytes.next_multiple_of(MIB);
    let end = (region.start_bytes + region.size_bytes) / MIB * MIB;
    let partitions = new_partitions(disk, start, end)?;
    Ok(sealed(beside_body(disk, encrypt, partitions, None)))
}

fn new_partitions(disk: &Disk, start: u64, end: u64) -> Result<Vec<PlannedPartition>, PlanRefusal> {
    let root_start = start + BOOT_BYTES;
    let root_bytes = end
        .checked_sub(root_start)
        .filter(|bytes| *bytes > 0)
        .ok_or(PlanRefusal::CantRead)?;
    let highest = disk
        .partitions
        .iter()
        .filter_map(|partition| partition.number)
        .max();
    let first_free = highest.unwrap_or_default() + 1;
    Ok(vec![
        boot_partition(first_free, start),
        root_partition(first_free + 1, root_start, root_bytes),
    ])
}

fn beside_body(
    disk: &Disk,
    encrypt: bool,
    partitions: Vec<PlannedPartition>,
    shrink: Option<PlannedShrink>,
) -> PlanBody {
    PlanBody {
        disk: disk.id.clone(),
        path: disk.path.clone(),
        model: disk.model.clone(),
        size_bytes: disk.size_bytes,
        typed_word: shrink.is_some().then_some(TypedWord::Shrink),
        encrypt,
        partitions,
        esp_volume_id: format!("{:08x}", Uuid::new_v4().as_fields().0),
        luks_uuid: encrypt.then(|| Uuid::new_v4().to_string()),
        signature: disk.signature.clone(),
        lost: Vec::new(),
        beside: Some(BesidePlan {
            boot: BootPlace::WindowsEsp {
                partuuid: Uuid::new_v4().to_string(),
                path: disk
                    .partitions
                    .first()
                    .map(|partition| partition.path.clone())
                    .unwrap_or_default(),
            },
            shrink,
            neighbours: disk
                .partitions
                .iter()
                .filter_map(|partition| partition.system.clone())
                .collect(),
            kept: disk.partitions.clone(),
        }),
    }
}

pub(super) fn shrink_bounds(disk: &Disk, number: u32) -> Result<ShrinkBounds, PlanRefusal> {
    for option in &disk.beside {
        let BesideKind::Shrink {
            partition,
            min_keep_bytes,
            max_keep_bytes,
            ..
        } = option.kind
        else {
            continue;
        };
        if partition != number {
            continue;
        }
        return match &option.availability {
            Availability::Available => Ok(ShrinkBounds {
                min_keep_bytes,
                max_keep_bytes,
            }),
            Availability::Refused { why } => Err(PlanRefusal::Refused(why.clone())),
        };
    }
    Err(PlanRefusal::NotOffered)
}

fn room_end(disk: &Disk, shrunk_start: u64) -> u64 {
    let next_start = disk
        .partitions
        .iter()
        .map(|partition| partition.start_bytes)
        .filter(|start| *start > shrunk_start)
        .min();
    let end = next_start.unwrap_or(disk.size_bytes - BACKUP_GPT_BYTES);
    end / MIB * MIB
}

fn boot_partition(number: u32, start_bytes: u64) -> PlannedPartition {
    PlannedPartition {
        number,
        role: PartitionRole::Xbootldr,
        start_bytes,
        size_bytes: BOOT_BYTES,
        type_guid: XBOOTLDR_TYPE.to_owned(),
        name: XBOOTLDR_NAME.to_owned(),
        partuuid: Uuid::new_v4().to_string(),
        no_auto: false,
    }
}

fn root_partition(number: u32, start_bytes: u64, size_bytes: u64) -> PlannedPartition {
    PlannedPartition {
        number,
        role: PartitionRole::Root,
        start_bytes,
        size_bytes,
        type_guid: ROOT_X86_64_TYPE.to_owned(),
        name: ROOT_NAME_WHILE_INSTALLING.to_owned(),
        partuuid: Uuid::new_v4().to_string(),
        no_auto: true,
    }
}

fn sealed(body: PlanBody) -> Plan {
    let canonical =
        serde_json::to_vec(&body).expect("a plan holds only strings, numbers and bools");
    let digest = units::hex(&Sha256::digest(&canonical));
    Plan { body, digest }
}
