use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;

use super::layout::Encryption;
use super::layout::EspPlace;
use super::layout::InstalledDisk;
use super::mounted;
use crate::devices::Devices;
use crate::runner::CRYPTSETUP;
use crate::runner::DMSETUP;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::runner::ToolOutput;
use crate::steps::StepContext;
use crate::steps::StepError;
use crate::steps::format::MAPPER_NAME;
use crate::steps::tool;

const CLOSE_TIMEOUT: Duration = Duration::from_mins(3);
const QUERY_TIMEOUT: Duration = Duration::from_secs(30);
const NOTHING_FOUND: i32 = 1;
const NO_SUCH_MAPPER: &str = "Device does not exist";
const MOST_MOUNTS_RELEASED: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub struct Released(());

pub async fn release_target<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    disk: &InstalledDisk,
    effect: &DiskEffect,
) -> Result<Released, StepError> {
    let runner = &context.runner;
    let mut devices = vec![disk.root_device(), disk.boot_device()];
    if let EspPlace::Windows { .. } = disk.esp {
        devices.push(disk.esp_device());
    }
    for device in devices {
        unmount_everywhere(runner, &device, effect).await?;
    }
    if let Encryption::Luks { uuid } = &disk.encryption {
        close_mapper(runner, uuid, effect).await?;
    }
    Ok(Released(()))
}

async fn unmount_everywhere<R: Runner>(
    runner: &R,
    device: &str,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    for _ in 0..MOST_MOUNTS_RELEASED {
        let points = mounted::mount_points(runner, &["--source", device], effect).await?;
        let Some(outermost) = points.iter().min_by_key(|point| point.len()) else {
            return Ok(());
        };
        mounted::unmount_recursively(runner, outermost, effect).await?;
    }
    Err(still_held(&format!("{device} is still mounted"), effect))
}

async fn close_mapper<R: Runner>(
    runner: &R,
    luks_uuid: &str,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let Some(dm_uuid) = mapper_uuid(runner, effect).await? else {
        return Ok(());
    };
    let ours = format!("CRYPT-LUKS2-{}-{MAPPER_NAME}", luks_uuid.replace('-', ""));
    if dm_uuid != ours {
        return Err(still_held(
            &format!("/dev/mapper/{MAPPER_NAME} is {dm_uuid}, not this install's volume"),
            effect,
        ));
    }
    let close = ToolCall::write(CRYPTSETUP, &["close", MAPPER_NAME], CLOSE_TIMEOUT);
    tool::succeeded(runner, &close, effect).await?;
    match mapper_uuid(runner, effect).await? {
        None => Ok(()),
        Some(_) => Err(still_held(
            &format!("/dev/mapper/{MAPPER_NAME} is still open"),
            effect,
        )),
    }
}

async fn mapper_uuid<R: Runner>(
    runner: &R,
    effect: &DiskEffect,
) -> Result<Option<String>, StepError> {
    let call = ToolCall::new(
        DMSETUP,
        &["info", "-c", "--noheadings", "-o", "uuid", MAPPER_NAME],
        QUERY_TIMEOUT,
    );
    let output = tool::finished(runner, &call, effect).await?;
    if output.succeeded() {
        let dm_uuid = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        return Ok(Some(dm_uuid));
    }
    if says_no_such_mapper(&output) {
        Ok(None)
    } else {
        Err(StepError::tool_failed(&call, &output, effect.clone()))
    }
}

fn says_no_such_mapper(output: &ToolOutput) -> bool {
    output.exit_code == NOTHING_FOUND
        && String::from_utf8_lossy(&output.stderr).contains(NO_SUCH_MAPPER)
}

fn still_held(why: &str, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::ToolFailed, effect.clone())
        .because(FailureReason::ReleaseFailed)
        .with_line(why)
}
