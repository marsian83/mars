use std::fmt::Write;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::PlannedPartition;

use super::StepError;
use super::sfdisk_dump::SfdiskTable;
use super::tool;
use crate::runner::PARTX;
use crate::runner::Runner;
use crate::runner::SFDISK;
use crate::runner::ToolCall;
use crate::runner::UDEVADM;
use crate::table::no_auto_sfdisk_attribute;
use crate::table::sectors;

pub(super) const TOOL_TIMEOUT: Duration = Duration::from_mins(1);
const SETTLE_TIMEOUT: Duration = Duration::from_secs(40);
const SETTLE_WAIT: &str = "--timeout=30";
pub(super) const GPT_HEADER: &str = "label: gpt\nunit: sectors\n\n";

pub(super) fn partition_line(partition: &PlannedPartition, sector_bytes: u64) -> Option<String> {
    let start = sectors(partition.start_bytes, sector_bytes)?;
    let size = sectors(partition.size_bytes, sector_bytes)?;
    let mut line = format!(
        "start={start}, size={size}, type={}, uuid={}, name=\"{}\"",
        partition.type_guid.to_ascii_uppercase(),
        partition.partuuid.to_ascii_uppercase(),
        partition.name
    );
    if partition.no_auto {
        write!(line, ", attrs=\"{}\"", no_auto_sfdisk_attribute())
            .expect("writing to a String never fails");
    }
    line.push('\n');
    Some(line)
}

pub(super) fn resize_line(start: u64, size: u64) -> String {
    format!("start={start}, size={size}\n")
}

pub(super) async fn write_table<R: Runner>(
    runner: &R,
    disk_path: &str,
    script: String,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let call = ToolCall::write(
        SFDISK,
        &[
            "--lock=yes",
            "--wipe",
            "always",
            "--wipe-partitions",
            "always",
            disk_path,
        ],
        TOOL_TIMEOUT,
    )
    .with_input(script);
    tool::succeeded(runner, &call, effect).await?;
    Ok(())
}

pub(super) async fn write_partition<R: Runner>(
    runner: &R,
    disk_path: &str,
    number: u32,
    line: String,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let number = number.to_string();
    let call = ToolCall::write(
        SFDISK,
        &["--lock=yes", "--no-reread", "-N", &number, disk_path],
        TOOL_TIMEOUT,
    )
    .with_input(line);
    tool::succeeded(runner, &call, effect).await?;
    Ok(())
}

pub(super) async fn delete_partition<R: Runner>(
    runner: &R,
    disk_path: &str,
    number: u32,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let number = number.to_string();
    let call = ToolCall::write(
        SFDISK,
        &["--lock=yes", "--no-reread", "--delete", disk_path, &number],
        TOOL_TIMEOUT,
    );
    tool::succeeded(runner, &call, effect).await?;
    Ok(())
}

pub(super) async fn dump<R: Runner>(
    runner: &R,
    disk_path: &str,
    effect: &DiskEffect,
    unreadable: ErrorCode,
) -> Result<SfdiskTable, StepError> {
    let call = ToolCall::new(SFDISK, &["--json", disk_path], TOOL_TIMEOUT);
    let output = tool::succeeded(runner, &call, effect).await?;
    SfdiskTable::parse(&output.stdout).map_err(|error| {
        StepError::new(unreadable, effect.clone()).with_line(format!("sfdisk --json: {error}"))
    })
}

pub(super) async fn tell_kernel<R: Runner>(
    runner: &R,
    disk_path: &str,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let update = ToolCall::write(PARTX, &["--update", disk_path], TOOL_TIMEOUT);
    tool::succeeded(runner, &update, effect).await?;
    let settle = ToolCall::new(UDEVADM, &["settle", SETTLE_WAIT], SETTLE_TIMEOUT);
    tool::succeeded(runner, &settle, effect).await?;
    Ok(())
}
