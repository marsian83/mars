use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::Plan;

use super::StepContext;
use super::StepError;
use crate::devices::Devices;
use crate::plan::ChosenDisk;
use crate::runner::Runner;
use crate::scan;
use crate::scan::ScannedDisk;

pub(crate) async fn scanned_disk_now<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    chosen: &ChosenDisk,
    effect: &DiskEffect,
) -> Result<ScannedDisk, StepError> {
    let shrink_target = plan
        .body
        .beside
        .as_ref()
        .and_then(|beside| beside.shrink.as_ref())
        .map(|shrink| shrink.path.as_str());
    scanned_disk_at(ctx, &plan.body.path, shrink_target, chosen, effect).await
}

pub(crate) async fn scanned_disk_at<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    disk_path: &str,
    shrink_target: Option<&str>,
    chosen: &ChosenDisk,
    effect: &DiskEffect,
) -> Result<ScannedDisk, StepError> {
    let (scan, beside) = scan::scan_for_beside(&ctx.runner, &ctx.devices, &ctx.system)
        .await
        .map_err(|error| {
            StepError::new(ErrorCode::ToolFailed, effect.clone())
                .because(FailureReason::ScanFailed)
                .with_line(error.to_string())
        })?;
    let (_, disk) = scan
        .find_again(&chosen.id, chosen.sequence, Some(disk_path))
        .ok_or_else(|| {
            StepError::new(ErrorCode::DiskChanged, effect.clone()).because(FailureReason::DiskGone)
        })?;
    match beside.refusal(&disk.view.path, shrink_target) {
        Some(why) => {
            Err(StepError::new(ErrorCode::DiskChanged, effect.clone())
                .with_line(format!("{why:?}")))
        }
        None => Ok(disk.clone()),
    }
}

pub(crate) fn disk_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}
