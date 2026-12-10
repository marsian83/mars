use std::fmt::Write;
use std::path::Path;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::Plan;
use mars_install_proto::PlannedPartition;

use super::ConfirmedWholeDisk;
use super::StepContext;
use super::StepError;
use super::StepErrorCode;
use super::disk_reads::table_now;
use super::failure::erased_and_unfinished;
use super::nodes;
use super::preflight::still_the_planned_disk;
use super::sfdisk_dump::NO_AUTO_ATTRIBUTE;
use super::sfdisk_dump::SfdiskTable;
use super::tool;
use crate::devices::Devices;
use crate::plan::ChosenDisk;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::table::TableKind;

const WIPEFS: &str = "/usr/bin/wipefs";
const SFDISK: &str = "/usr/bin/sfdisk";
const PARTX: &str = "/usr/bin/partx";
const UDEVADM: &str = "/usr/bin/udevadm";
const WRITE_TIMEOUT: Duration = Duration::from_secs(60);
const SETTLE_TIMEOUT: Duration = Duration::from_secs(40);
const SETTLE_WAIT: &str = "--timeout=30";
pub(super) const NO_AUTO_BIT: u64 = 1 << 63;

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
) -> Result<Partitioned, StepError> {
    let disk = still_the_planned_disk(ctx, plan, chosen).await?;
    let sector_bytes = disk.view.logical_sector_bytes;
    let script = sfdisk_script(plan, sector_bytes)?;
    let erased = erased_and_unfinished();
    let disk_path = disk.view.path.as_str();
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
    let write_table = ToolCall::write(
        SFDISK,
        &[
            "--lock=yes",
            "--wipe",
            "always",
            "--wipe-partitions",
            "always",
            disk_path,
        ],
        WRITE_TIMEOUT,
    )
    .with_input(script);
    tool::succeeded(&ctx.runner, &write_table, &erased).await?;
    let tell_kernel = ToolCall::write(PARTX, &["--update", disk_path], WRITE_TIMEOUT);
    tool::succeeded(&ctx.runner, &tell_kernel, &erased).await?;
    let settle = ToolCall::new(UDEVADM, &["settle", SETTLE_WAIT], SETTLE_TIMEOUT);
    tool::succeeded(&ctx.runner, &settle, &erased).await?;
    verify_table(ctx, plan, disk_path, sector_bytes).await?;
    let disk_kernel_name = Path::new(disk_path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| verify_failed("the disk's path names no device"))?;
    let [esp, root] = plan.body.partitions.as_slice() else {
        return Err(verify_failed("a whole-disk plan has an ESP and a root"));
    };
    Ok(Partitioned {
        disk_path: disk_path.to_owned(),
        esp: new_partition(ctx, esp, &disk_kernel_name)?,
        root: new_partition(ctx, root, &disk_kernel_name)?,
        disk_kernel_name,
    })
}

fn sfdisk_script(plan: &Plan, sector_bytes: u64) -> Result<String, StepError> {
    let mut script = String::from("label: gpt\nunit: sectors\n\n");
    for partition in &plan.body.partitions {
        let (Some(start), Some(size)) = (
            sectors(partition.start_bytes, sector_bytes),
            sectors(partition.size_bytes, sector_bytes),
        ) else {
            return Err(
                StepError::new(StepErrorCode::DiskChanged, DiskEffect::Untouched)
                    .about("the plan does not fall on the disk's sectors".to_owned()),
            );
        };
        write!(
            script,
            "start={start}, size={size}, type={}, uuid={}, name=\"{}\"",
            partition.type_guid.to_ascii_uppercase(),
            partition.partuuid.to_ascii_uppercase(),
            partition.name
        )
        .expect("writing to a String never fails");
        if partition.no_auto {
            write!(script, ", attrs=\"{NO_AUTO_ATTRIBUTE}\"")
                .expect("writing to a String never fails");
        }
        script.push('\n');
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
    let dump = ToolCall::new(SFDISK, &["--json", disk_path], WRITE_TIMEOUT);
    let output = tool::succeeded(&ctx.runner, &dump, &erased).await?;
    let listed = SfdiskTable::parse(&output.stdout)
        .map_err(|error| verify_failed(&format!("sfdisk --json: {error}")))?;
    if !listed.is_exactly(&plan.body.partitions, sector_bytes) {
        return Err(verify_failed("sfdisk lists a table other than the plan"));
    }
    let read = table_now(&ctx.disks, disk_path, &erased).await?;
    let TableKind::Gpt(gpt) = read.kind else {
        return Err(verify_failed(
            "the new table does not read back as a whole GPT",
        ));
    };
    let matches_plan = !gpt.hybrid_mbr
        && gpt.entries.len() == plan.body.partitions.len()
        && gpt
            .entries
            .iter()
            .zip(&plan.body.partitions)
            .all(|(entry, planned)| {
                let attributes = if planned.no_auto { NO_AUTO_BIT } else { 0 };
                entry.number == planned.number
                    && Some(entry.first_lba) == sectors(planned.start_bytes, sector_bytes)
                    && Some(entry.last_lba + 1)
                        == sectors(planned.start_bytes + planned.size_bytes, sector_bytes)
                    && entry.type_guid.to_string() == planned.type_guid.to_ascii_lowercase()
                    && entry.unique_guid.to_string() == planned.partuuid.to_ascii_lowercase()
                    && entry.name == planned.name
                    && entry.attributes == attributes
            });
    if matches_plan {
        Ok(())
    } else {
        Err(verify_failed(
            "the table read from the disk differs from the plan",
        ))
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

pub(crate) fn sectors(bytes: u64, sector_bytes: u64) -> Option<u64> {
    bytes
        .is_multiple_of(sector_bytes)
        .then(|| bytes / sector_bytes)
}

fn verify_failed(what: &str) -> StepError {
    StepError::new(StepErrorCode::VerifyFailed, erased_and_unfinished()).about(what.to_owned())
}
