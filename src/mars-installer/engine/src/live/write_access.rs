use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;

use super::live_steps::LiveContext;
use super::tools::BLOCKDEV;
use super::tools::QUICK;
use crate::runner::ToolCall;
use crate::steps::StepError;
use crate::steps::tool;

const READ_ONLY: &str = "1";
const WRITABLE: &str = "0";

pub(super) async fn made_writable(
    ctx: &LiveContext,
    devices: &[&str],
    effect: &DiskEffect,
) -> Result<Vec<String>, StepError> {
    let mut flipped = Vec::new();
    for device in devices {
        let flip = async {
            if !is_read_only(ctx, device, effect).await? {
                return Ok(false);
            }
            set_flag(ctx, "--setrw", &[device], effect).await?;
            Ok(true)
        };
        match flip.await {
            Ok(true) => flipped.push((*device).to_owned()),
            Ok(false) => {}
            Err(error) => {
                back_to_read_only(ctx, &flipped, effect).await?;
                return Err(error);
            }
        }
    }
    Ok(flipped)
}

pub(super) async fn back_to_read_only(
    ctx: &LiveContext,
    devices: &[String],
    effect: &DiskEffect,
) -> Result<(), StepError> {
    if devices.is_empty() {
        return Ok(());
    }
    let devices: Vec<&str> = devices.iter().map(String::as_str).collect();
    set_flag(ctx, "--setro", &devices, effect).await
}

pub(super) async fn set_read_only(
    ctx: &LiveContext,
    devices: &[&str],
    effect: &DiskEffect,
) -> Result<(), StepError> {
    set_flag(ctx, "--setro", devices, effect).await
}

async fn is_read_only(
    ctx: &LiveContext,
    device: &str,
    effect: &DiskEffect,
) -> Result<bool, StepError> {
    let call = ToolCall::new(BLOCKDEV, &["--getro", device], QUICK);
    let output = tool::succeeded(&ctx.runner, &call, effect).await?;
    match String::from_utf8_lossy(&output.stdout).trim() {
        READ_ONLY => Ok(true),
        WRITABLE => Ok(false),
        other => Err(StepError::new(ErrorCode::ToolFailed, effect.clone())
            .with_line(format!("blockdev --getro {device} printed {other:?}"))),
    }
}

async fn set_flag(
    ctx: &LiveContext,
    flag: &str,
    devices: &[&str],
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let mut args = vec![flag];
    args.extend_from_slice(devices);
    let call = ToolCall::write(BLOCKDEV, &args, QUICK);
    tool::succeeded(&ctx.runner, &call, effect).await?;
    Ok(())
}
