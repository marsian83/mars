use std::path::Path;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::Plan;
use mars_install_proto::PlannedPartition;

use super::ConfirmedWholeDisk;
use super::StepContext;
use super::StepError;
use super::disk_ledger::DiskLedger;
use super::disk_ledger::DiskWork;
use super::disk_reads::table_now;
use super::failure::erased_and_unfinished;
use super::nodes;
use super::preflight::still_the_planned_disk;
use super::sfdisk;
use super::tool;
use crate::devices::Devices;
use crate::plan::ChosenDisk;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::runner::WIPEFS;
use crate::table::TableKind;
use crate::table::matches_planned;

const WRITE_TIMEOUT: Duration = Duration::from_mins(1);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partitioned {
    pub disk_path: String,
    pub disk_kernel_name: String,
    pub esp: NewPartition,
    pub root: NewPartition,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPartition {
    pub number: u32,
    pub partuuid: String,
    pub node: String,
    pub kernel_name: String,
}

pub async fn partition_whole_disk<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    chosen: &ChosenDisk,
    target: &ConfirmedWholeDisk,
    ledger: &mut DiskLedger,
) -> Result<Partitioned, StepError> {
    let disk = still_the_planned_disk(ctx, plan, chosen).await?;
    let sector_bytes = disk.view.logical_sector_bytes;
    let script = sfdisk_script(plan, sector_bytes)?;
    let erased = erased_and_unfinished();
    let disk_path = disk.view.path.as_str();
    ledger.record(DiskWork::Erased);
    for partition in &target.disk().view.partitions {
        let call = ToolCall::write(
            WIPEFS,
            &["--all", "--lock=yes", &partition.path],
            WRITE_TIMEOUT,
        );
        tool::succeeded(&ctx.runner, &call, &erased).await?;
    }
    let wipe_disk = ToolCall::write(WIPEFS, &["--all", "--lock=yes", disk_path], WRITE_TIMEOUT);
    tool::succeeded(&ctx.runner, &wipe_disk, &erased).await?;
    sfdisk::write_table(&ctx.runner, disk_path, script, &erased).await?;
    sfdisk::tell_kernel(&ctx.runner, disk_path, &erased).await?;
    verify_table(ctx, plan, disk_path, sector_bytes).await?;
    let disk_kernel_name = Path::new(disk_path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| verify_failed("the disk's path names no device"))?;
    let [esp, root] = plan.body.partitions.as_slice() else {
        return Err(verify_failed("a whole-disk plan has an ESP and a root")
            .because(FailureReason::NotThisPlan));
    };
    Ok(Partitioned {
        disk_path: disk_path.to_owned(),
        esp: new_partition(ctx, esp, &disk_kernel_name)?,
        root: new_partition(ctx, root, &disk_kernel_name)?,
        disk_kernel_name,
    })
}

fn sfdisk_script(plan: &Plan, sector_bytes: u64) -> Result<String, StepError> {
    let mut script = String::from(sfdisk::GPT_HEADER);
    for partition in &plan.body.partitions {
        let Some(line) = sfdisk::partition_line(partition, sector_bytes) else {
            return Err(
                StepError::new(ErrorCode::DiskChanged, DiskEffect::Untouched)
                    .because(FailureReason::NotOnSectors),
            );
        };
        script.push_str(&line);
    }
    Ok(script)
}

async fn verify_table<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    disk_path: &str,
    sector_bytes: u64,
) -> Result<(), StepError> {
    let erased = erased_and_unfinished();
    let listed = sfdisk::dump(&ctx.runner, disk_path, &erased, ErrorCode::VerifyFailed).await?;
    if !listed.is_exactly(&plan.body.partitions, sector_bytes) {
        return Err(verify_failed("sfdisk lists a table other than the plan")
            .because(FailureReason::ReadBackDiffers));
    }
    let read = table_now(&ctx.disks, disk_path, &erased).await?;
    let TableKind::Gpt(gpt) = read.kind else {
        return Err(
            verify_failed("the new table does not read back as a whole GPT")
                .because(FailureReason::ReadBackDiffers),
        );
    };
    let matches_plan = !gpt.hybrid_mbr
        && gpt.entries.len() == plan.body.partitions.len()
        && gpt
            .entries
            .iter()
            .zip(&plan.body.partitions)
            .all(|(entry, planned)| matches_planned(entry, planned, sector_bytes));
    if matches_plan {
        Ok(())
    } else {
        Err(
            verify_failed("the table read from the disk differs from the plan")
                .because(FailureReason::ReadBackDiffers),
        )
    }
}

pub(super) fn new_partition<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    planned: &PlannedPartition,
    disk_kernel_name: &str,
) -> Result<NewPartition, StepError> {
    let node = nodes::partition_by_partuuid(&ctx.system, &planned.partuuid).map_err(|error| {
        verify_failed(&format!(
            "no node for partition {}: {error}",
            planned.partuuid
        ))
    })?;
    if node.disk_kernel_name != disk_kernel_name || node.number != planned.number {
        return Err(verify_failed(&format!(
            "partition {} is {} on {}, not number {} on {disk_kernel_name}",
            planned.partuuid, node.number, node.disk_kernel_name, planned.number
        )));
    }
    Ok(NewPartition {
        number: planned.number,
        partuuid: planned.partuuid.clone(),
        node: nodes::partuuid_path(&planned.partuuid),
        kernel_name: node.kernel_name,
    })
}

fn verify_failed(what: &str) -> StepError {
    StepError::new(ErrorCode::VerifyFailed, DiskEffect::Untouched).with_line(what)
}
