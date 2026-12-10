use mars_install_proto::BesidePlan;
use mars_install_proto::BootPlace;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::PartitionRole;
use mars_install_proto::Plan;
use mars_install_proto::PlannedPartition;

use super::Partitioned;
use super::StepContext;
use super::StepError;
use super::beside_disk::disk_name;
use super::beside_disk::scanned_disk_now;
use super::beside_undo::undo_beside;
use super::disk_ledger::DiskLedger;
use super::disk_ledger::DiskWork;
use super::disk_reads::fingerprint_now;
use super::nodes;
use super::partition::new_partition;
use super::sfdisk;
use super::shrink_table::read_gpt;
use super::write_image::noting_cleanup;
use crate::devices::Devices;
use crate::journal::RecordedPartition;
use crate::plan::ChosenDisk;
use crate::plan::PartitionExtent;
use crate::plan::TableSeen;
use crate::runner::Runner;
use crate::scan::ESP_TYPE;
use crate::scan::XBOOTLDR_TYPE;
use crate::table::Gpt;
use crate::table::matches_planned;
use crate::table::same_guid_text;
use crate::table::sectors;

const NOTHING_IN_FLIGHT: DiskEffect = DiskEffect::Untouched;

fn changed(reason: FailureReason) -> StepError {
    StepError::new(ErrorCode::DiskChanged, NOTHING_IN_FLIGHT).because(reason)
}

pub(crate) fn expected_extents(beside: &BesidePlan) -> Option<Vec<PartitionExtent>> {
    let mut extents = Vec::new();
    for kept in &beside.kept {
        let number = kept.number?;
        let size_bytes = match &beside.shrink {
            Some(shrink) if shrink.partition == number => shrink.new_size_bytes,
            _ => kept.size_bytes,
        };
        extents.push(PartitionExtent {
            number,
            start_bytes: kept.start_bytes,
            size_bytes,
        });
    }
    extents.sort_unstable();
    Some(extents)
}

fn planned_pair(
    plan: &Plan,
    beside: &BesidePlan,
) -> Result<(PlannedPartition, PlannedPartition), StepError> {
    let [boot, root] = plan.body.partitions.as_slice() else {
        return Err(changed(FailureReason::NotThisPlan));
    };
    let boot_fits = match (&beside.boot, boot.role) {
        (BootPlace::OwnEsp, PartitionRole::Esp) => same_guid_text(&boot.type_guid, ESP_TYPE),
        (BootPlace::WindowsEsp { .. }, PartitionRole::Xbootldr) => {
            same_guid_text(&boot.type_guid, XBOOTLDR_TYPE)
        }
        _ => false,
    };
    if !boot_fits || root.role != PartitionRole::Root || !root.no_auto {
        return Err(changed(FailureReason::NotThisPlan));
    }
    Ok((boot.clone(), root.clone()))
}

pub async fn partition_beside<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    chosen: &ChosenDisk,
    ledger: &mut DiskLedger,
) -> Result<Partitioned, StepError> {
    let beside = plan
        .body
        .beside
        .as_ref()
        .ok_or_else(|| changed(FailureReason::NotThisPlan))?;
    let (boot, root) = planned_pair(plan, beside)?;
    let disk = scanned_disk_now(ctx, plan, chosen, &NOTHING_IN_FLIGHT).await?;
    let sector = disk.view.logical_sector_bytes;
    let disk_path = disk.view.path.clone();
    let expected = expected_extents(beside).ok_or_else(|| changed(FailureReason::NotThisPlan))?;
    let seen = fingerprint_now(&ctx.disks, &disk, &ctx.system).await?;
    let table_as_predicted = match &seen.table {
        TableSeen::Gpt { partitions } => {
            let mut listed = partitions.clone();
            listed.sort_unstable();
            listed == expected
        }
        _ => false,
    };
    let same = table_as_predicted
        && seen.size_bytes == plan.body.size_bytes
        && seen.disk_seq == chosen.sequence
        && seen.device_number == disk.device_number;
    if !same {
        return Err(changed(FailureReason::TableChanged));
    }
    let before = read_gpt(ctx, &disk_path, &NOTHING_IN_FLIGHT).await?;
    check_room(ctx, &before, plan, &disk_path, sector).await?;
    let planned = [boot, root];
    let written = write_and_verify(ctx, &disk_path, &planned, &before, sector, ledger).await;
    match written.and_then(|()| finish(ctx, &disk_path, &planned)) {
        Ok(partitioned) => Ok(partitioned),
        Err(error) => {
            let undone = undo_beside(ctx, ledger, &disk_path, chosen).await;
            Err(StepError {
                disk_effect: NOTHING_IN_FLIGHT,
                ..noting_cleanup(error, undone.map(drop))
            })
        }
    }
}

fn finish<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    disk_path: &str,
    planned: &[PlannedPartition; 2],
) -> Result<Partitioned, StepError> {
    let disk_kernel_name = disk_name(disk_path);
    Ok(Partitioned {
        disk_path: disk_path.to_owned(),
        esp: new_partition(ctx, &planned[0], &disk_kernel_name)?,
        root: new_partition(ctx, &planned[1], &disk_kernel_name)?,
        disk_kernel_name,
    })
}

async fn check_room<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    before: &Gpt,
    plan: &Plan,
    disk_path: &str,
    sector: u64,
) -> Result<(), StepError> {
    let listed = sfdisk::dump(
        &ctx.runner,
        disk_path,
        &NOTHING_IN_FLIGHT,
        ErrorCode::DiskChanged,
    )
    .await?;
    let wanted = before
        .entries
        .iter()
        .map(|entry| (entry.first_lba, entry.last_lba - entry.first_lba + 1))
        .collect();
    if !listed.lists_extents(wanted) {
        return Err(changed(FailureReason::ReadBackDiffers));
    }
    for planned in &plan.body.partitions {
        let (Some(first), Some(size)) = (
            sectors(planned.start_bytes, sector),
            sectors(planned.size_bytes, sector),
        ) else {
            return Err(changed(FailureReason::NotOnSectors));
        };
        let last = first + size - 1;
        let overlaps = before
            .entries
            .iter()
            .any(|entry| first <= entry.last_lba && entry.first_lba <= last);
        let taken = before.entries.iter().any(|entry| {
            entry.number == planned.number || entry.unique_guid.matches_text(&planned.partuuid)
        });
        let outside = first < before.first_usable_lba || last > before.last_usable_lba;
        let node_exists = nodes::partition_by_partuuid(&ctx.system, &planned.partuuid).is_ok();
        if overlaps || taken || outside || node_exists {
            return Err(changed(FailureReason::TableChanged));
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate input of one call and no subset of them is passed around together"
)]
async fn write_and_verify<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    disk_path: &str,
    planned: &[PlannedPartition; 2],
    before: &Gpt,
    sector: u64,
    ledger: &mut DiskLedger,
) -> Result<(), StepError> {
    let effect = &NOTHING_IN_FLIGHT;
    for partition in planned {
        let line = sfdisk::partition_line(partition, sector)
            .ok_or_else(|| changed(FailureReason::NotOnSectors))?;
        ledger.record(DiskWork::PartitionCreated(RecordedPartition::from(
            partition,
        )));
        sfdisk::write_partition(&ctx.runner, disk_path, partition.number, line, effect).await?;
    }
    sfdisk::tell_kernel(&ctx.runner, disk_path, effect).await?;
    let after = read_gpt(ctx, disk_path, effect).await?;
    verify_added(before, &after, planned, sector).map_err(|why| {
        StepError::new(ErrorCode::VerifyFailed, NOTHING_IN_FLIGHT)
            .because(FailureReason::ReadBackDiffers)
            .with_line(why)
    })?;
    let listed = sfdisk::dump(&ctx.runner, disk_path, effect, ErrorCode::VerifyFailed).await?;
    let wanted = after
        .entries
        .iter()
        .map(|entry| (entry.first_lba, entry.last_lba - entry.first_lba + 1))
        .collect();
    if !listed.lists_extents(wanted) {
        return Err(StepError::new(ErrorCode::VerifyFailed, NOTHING_IN_FLIGHT)
            .because(FailureReason::ReadBackDiffers));
    }
    Ok(())
}

fn verify_added(
    before: &Gpt,
    after: &Gpt,
    planned: &[PlannedPartition; 2],
    sector: u64,
) -> Result<(), String> {
    if after.disk_guid != before.disk_guid || after.hybrid_mbr {
        return Err("the disk's identity changed".to_owned());
    }
    if after.entries.len() != before.entries.len() + planned.len() {
        return Err("the table does not hold exactly the planned new partitions".to_owned());
    }
    for was in &before.entries {
        if !after.entries.contains(was) {
            return Err(format!("partition {} changed", was.number));
        }
    }
    for partition in planned {
        let found = after
            .entries
            .iter()
            .any(|entry| matches_planned(entry, partition, sector));
        if !found {
            return Err(format!("partition {} is not as planned", partition.number));
        }
    }
    Ok(())
}
