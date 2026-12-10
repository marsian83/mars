use std::fmt::Write;
use std::time::Duration;

use mars_install_proto::BesidePlan;
use mars_install_proto::BootPlace;
use mars_install_proto::DiskEffect;
use mars_install_proto::PartitionRole;
use mars_install_proto::Plan;
use mars_install_proto::PlannedPartition;
use mars_install_proto::PlannedShrink;
use mars_install_proto::UnfinishedAction;

use super::Partitioned;
use super::StepContext;
use super::StepError;
use super::StepErrorCode;
use super::beside_disk::disk_name;
use super::beside_disk::scanned_disk_at;
use super::beside_disk::scanned_disk_now;
use super::disk_reads::fingerprint_now;
use super::nodes;
use super::partition::NO_AUTO_BIT;
use super::partition::new_partition;
use super::partition::sectors;
use super::sfdisk_dump::NO_AUTO_ATTRIBUTE;
use super::sfdisk_dump::SfdiskTable;
use super::shrink_guard::shrunk_effect;
use super::shrink_table::read_gpt;
use super::tool;
use crate::devices::Devices;
use crate::journal::NvramRecord;
use crate::journal::RecordedPartition;
use crate::plan::ChosenDisk;
use crate::plan::PartitionExtent;
use crate::plan::TableSeen;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::table::Gpt;

const SFDISK: &str = "/usr/bin/sfdisk";
const PARTX: &str = "/usr/bin/partx";
const UDEVADM: &str = "/usr/bin/udevadm";
const WRITE_TIMEOUT: Duration = Duration::from_secs(60);
const SETTLE_TIMEOUT: Duration = Duration::from_secs(40);
const SETTLE_WAIT: &str = "--timeout=30";
const ESP_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
const XBOOTLDR_TYPE: &str = "bc13c2ff-59e6-4262-a352-b275fd6f7172";

fn before_effect(beside: &BesidePlan) -> DiskEffect {
    match &beside.shrink {
        Some(shrink) => shrunk_effect(shrink),
        None => DiskEffect::Untouched,
    }
}

fn changed(effect: &DiskEffect, why: &str) -> StepError {
    StepError::new(StepErrorCode::DiskChanged, effect.clone()).about(why.to_owned())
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
    let effect = before_effect(beside);
    let [boot, root] = plan.body.partitions.as_slice() else {
        return Err(changed(
            &effect,
            "a beside plan has a boot partition and a root",
        ));
    };
    let boot_fits = match (&beside.boot, boot.role) {
        (BootPlace::OwnEsp, PartitionRole::Esp) => boot.type_guid.eq_ignore_ascii_case(ESP_TYPE),
        (BootPlace::WindowsEsp { .. }, PartitionRole::Xbootldr) => {
            boot.type_guid.eq_ignore_ascii_case(XBOOTLDR_TYPE)
        }
        _ => false,
    };
    if !boot_fits || root.role != PartitionRole::Root || !root.no_auto {
        return Err(changed(
            &effect,
            "the planned partitions do not fit the boot plan",
        ));
    }
    Ok((boot.clone(), root.clone()))
}

pub async fn partition_beside<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    chosen: &ChosenDisk,
) -> Result<Partitioned, StepError> {
    let beside = plan.body.beside.as_ref().ok_or_else(|| {
        changed(
            &DiskEffect::Untouched,
            "a whole-disk plan is partitioned by partition_whole_disk",
        )
    })?;
    let effect = before_effect(beside);
    let (boot, root) = planned_pair(plan, beside)?;
    let disk = scanned_disk_now(ctx, plan, chosen, &effect).await?;
    let sector = disk.view.logical_sector_bytes;
    let disk_path = disk.view.path.clone();
    let expected = expected_extents(beside)
        .ok_or_else(|| changed(&effect, "a kept partition has no number"))?;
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
        return Err(changed(&effect, "the disk is not as the plan predicted"));
    }
    let before = read_gpt(ctx, &disk_path, &effect).await?;
    check_room(ctx, &before, plan, &disk_path, sector, &effect).await?;
    let planned = [boot, root];
    match write_and_verify(ctx, &disk_path, &planned, &before, sector, &effect).await {
        Ok(()) => finish(ctx, &disk_path, &planned),
        Err(error) => {
            let effect_after = match undo_beside_partitions(ctx, plan, chosen).await {
                Ok(undone) => undone,
                Err(failed) => failed.disk_effect,
            };
            Err(StepError {
                disk_effect: effect_after,
                ..error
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
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let dump = ToolCall::new(SFDISK, &["--json", disk_path], WRITE_TIMEOUT);
    let output = tool::succeeded(&ctx.runner, &dump, effect).await?;
    let listed = SfdiskTable::parse(&output.stdout)
        .map_err(|error| changed(effect, &format!("sfdisk --json: {error}")))?;
    let wanted = before
        .entries
        .iter()
        .map(|entry| (entry.first_lba, entry.last_lba - entry.first_lba + 1))
        .collect();
    if !listed.lists_extents(wanted) {
        return Err(changed(
            effect,
            "sfdisk and the engine read different tables",
        ));
    }
    for planned in &plan.body.partitions {
        let (Some(first), Some(size)) = (
            sectors(planned.start_bytes, sector),
            sectors(planned.size_bytes, sector),
        ) else {
            return Err(changed(
                effect,
                "the plan does not fall on the disk's sectors",
            ));
        };
        let last = first + size - 1;
        let overlaps = before
            .entries
            .iter()
            .any(|entry| first <= entry.last_lba && entry.first_lba <= last);
        let taken = before.entries.iter().any(|entry| {
            entry.number == planned.number
                || entry
                    .unique_guid
                    .to_string()
                    .eq_ignore_ascii_case(&planned.partuuid)
        });
        let outside = first < before.first_usable_lba || last > before.last_usable_lba;
        let node_exists = nodes::partition_by_partuuid(&ctx.system, &planned.partuuid).is_ok();
        if overlaps || taken || outside || node_exists {
            return Err(changed(effect, "the room is no longer free"));
        }
    }
    Ok(())
}

async fn write_and_verify<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    disk_path: &str,
    planned: &[PlannedPartition; 2],
    before: &Gpt,
    sector: u64,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    for partition in planned {
        let script = script_line(partition, sector)
            .ok_or_else(|| changed(effect, "the plan does not fall on the disk's sectors"))?;
        let number = partition.number.to_string();
        let write = ToolCall::write(
            SFDISK,
            &["--lock=yes", "--no-reread", "-N", &number, disk_path],
            WRITE_TIMEOUT,
        )
        .with_input(script);
        tool::succeeded(&ctx.runner, &write, effect).await?;
    }
    tell_kernel(ctx, disk_path, effect).await?;
    let after = read_gpt(ctx, disk_path, effect).await?;
    verify_added(before, &after, planned, sector)
        .map_err(|why| StepError::new(StepErrorCode::VerifyFailed, effect.clone()).about(why))?;
    let dump = ToolCall::new(SFDISK, &["--json", disk_path], WRITE_TIMEOUT);
    let output = tool::succeeded(&ctx.runner, &dump, effect).await?;
    let listed = SfdiskTable::parse(&output.stdout).map_err(|error| {
        StepError::new(StepErrorCode::VerifyFailed, effect.clone()).about(error.to_string())
    })?;
    let wanted = after
        .entries
        .iter()
        .map(|entry| (entry.first_lba, entry.last_lba - entry.first_lba + 1))
        .collect();
    if !listed.lists_extents(wanted) {
        return Err(StepError::new(StepErrorCode::VerifyFailed, effect.clone())
            .about("sfdisk lists a table other than the one read back".to_owned()));
    }
    Ok(())
}

async fn tell_kernel<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    disk_path: &str,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let update = ToolCall::write(PARTX, &["--update", disk_path], WRITE_TIMEOUT);
    tool::succeeded(&ctx.runner, &update, effect).await?;
    let settle = ToolCall::new(UDEVADM, &["settle", SETTLE_WAIT], SETTLE_TIMEOUT);
    tool::succeeded(&ctx.runner, &settle, effect).await?;
    Ok(())
}

fn script_line(partition: &PlannedPartition, sector: u64) -> Option<String> {
    let start = sectors(partition.start_bytes, sector)?;
    let size = sectors(partition.size_bytes, sector)?;
    let mut line = format!(
        "start={start}, size={size}, type={}, uuid={}, name=\"{}\"",
        partition.type_guid.to_ascii_uppercase(),
        partition.partuuid.to_ascii_uppercase(),
        partition.name
    );
    if partition.no_auto {
        write!(line, ", attrs=\"{NO_AUTO_ATTRIBUTE}\"").expect("writing to a String never fails");
    }
    line.push('\n');
    Some(line)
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
        let attributes = if partition.no_auto { NO_AUTO_BIT } else { 0 };
        let found = after.entries.iter().any(|entry| {
            entry.number == partition.number
                && Some(entry.first_lba) == sectors(partition.start_bytes, sector)
                && Some(entry.last_lba + 1)
                    == sectors(partition.start_bytes + partition.size_bytes, sector)
                && entry.type_guid.to_string() == partition.type_guid.to_ascii_lowercase()
                && entry.unique_guid.to_string() == partition.partuuid.to_ascii_lowercase()
                && entry.name == partition.name
                && entry.attributes == attributes
        });
        if !found {
            return Err(format!("partition {} is not as planned", partition.number));
        }
    }
    Ok(())
}

pub async fn undo_beside_partitions<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    chosen: &ChosenDisk,
) -> Result<DiskEffect, StepError> {
    let beside = plan.body.beside.as_ref().ok_or_else(|| {
        changed(
            &beside_unfinished(),
            "a whole-disk plan has no beside partitions to remove",
        )
    })?;
    let ours = OursOnDisk {
        disk_path: &plan.body.path,
        partitions: plan.body.partitions.iter().map(RecordedPartition::from).collect(),
        shrink: beside.shrink.as_ref(),
    };
    remove_ours(ctx, &ours, chosen).await
}

pub async fn undo_recorded_partitions<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    record: &NvramRecord,
    disk_path: &str,
    chosen: &ChosenDisk,
) -> Result<DiskEffect, StepError> {
    let ours = OursOnDisk {
        disk_path,
        partitions: record.partitions.clone(),
        shrink: record.shrink.as_ref(),
    };
    remove_ours(ctx, &ours, chosen).await
}

struct OursOnDisk<'plan> {
    disk_path: &'plan str,
    partitions: Vec<RecordedPartition>,
    shrink: Option<&'plan PlannedShrink>,
}

fn beside_unfinished() -> DiskEffect {
    DiskEffect::Unfinished {
        next_boot_offers: vec![
            UnfinishedAction::Remove,
            UnfinishedAction::InstallAgain,
            UnfinishedAction::Leave,
        ],
    }
}

async fn remove_ours<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    ours: &OursOnDisk<'_>,
    chosen: &ChosenDisk,
) -> Result<DiskEffect, StepError> {
    let unfinished = beside_unfinished();
    let disk_path = ours.disk_path;
    let shrink_target = ours.shrink.map(|shrink| shrink.path.as_str());
    let sector = scanned_disk_at(ctx, disk_path, shrink_target, chosen, &unfinished)
        .await?
        .view
        .logical_sector_bytes;
    let before = read_gpt(ctx, disk_path, &unfinished).await?;
    let mut deleted = Vec::new();
    for recorded in &ours.partitions {
        let Some(entry) = before.entries.iter().find(|entry| {
            entry
                .unique_guid
                .to_string()
                .eq_ignore_ascii_case(&recorded.partuuid)
        }) else {
            continue;
        };
        let same = entry.number == recorded.number
            && entry.first_lba * sector == recorded.start_bytes
            && (entry.last_lba + 1) * sector == recorded.start_bytes + recorded.size_bytes;
        if !same {
            return Err(changed(
                &unfinished,
                "a partition of ours was changed; leaving it",
            ));
        }
        let number = recorded.number.to_string();
        let delete = ToolCall::write(
            SFDISK,
            &["--lock=yes", "--no-reread", "--delete", disk_path, &number],
            WRITE_TIMEOUT,
        );
        tool::succeeded(&ctx.runner, &delete, &unfinished).await?;
        deleted.push(entry.number);
    }
    let after = read_gpt(ctx, disk_path, &unfinished).await?;
    let kept: Vec<_> = before
        .entries
        .iter()
        .filter(|entry| !deleted.contains(&entry.number))
        .collect();
    if after.entries.iter().collect::<Vec<_>>() != kept {
        return Err(StepError::new(StepErrorCode::VerifyFailed, unfinished)
            .about("the table is not the one from before the install".to_owned()));
    }
    let removed = match ours.shrink {
        Some(shrink) => shrunk_effect(shrink),
        None => DiskEffect::RolledBack,
    };
    if !deleted.is_empty() {
        tell_kernel(ctx, disk_path, &removed).await?;
    }
    Ok(removed)
}
