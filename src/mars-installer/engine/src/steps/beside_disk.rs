use mars_install_proto::Availability;
use mars_install_proto::DiskEffect;
use mars_install_proto::Plan;

use super::StepContext;
use super::StepError;
use super::StepErrorCode;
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
    let scan = scan::scan(&ctx.runner, &ctx.devices, &ctx.system)
        .await
        .map_err(|error| {
            StepError::new(StepErrorCode::ToolFailed, effect.clone()).about(error.to_string())
        })?;
    let disk = scan
        .disk(&chosen.id)
        .filter(|scanned| scanned.view.sequence == Some(chosen.sequence))
        .filter(|scanned| scanned.view.path == plan.body.path)
        .cloned()
        .ok_or_else(|| {
            StepError::new(StepErrorCode::DiskChanged, effect.clone())
                .about("the disk is gone or was replugged".to_owned())
        })?;
    if let Availability::Refused { why } = &disk.view.whole {
        return Err(
            StepError::new(StepErrorCode::DiskChanged, effect.clone()).about(format!("{why:?}"))
        );
    }
    Ok(disk)
}

pub(crate) fn disk_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}
