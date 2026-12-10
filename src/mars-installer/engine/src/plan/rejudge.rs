use std::sync::Arc;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::Plan;
use mars_install_proto::PlannedShrink;
use mars_install_proto::Region;

use super::BesideState;
use super::ChosenDisk;
use super::Fingerprint;
use super::beside_gates::disk_refusal;
use super::beside_gates::free_space_refusal;
use super::beside_gates::round_down_mib;
use super::beside_gates::shrink_judgement;
use super::beside_plan::boot_place;
use super::digest_of;
use super::now::scan_filled;
use crate::devices::Devices;
use crate::runner::Runner;
use crate::scan::DiskSurvey;
use crate::scan::ScannedDisk;
use crate::scan::Survey;
use crate::steps::StepContext;
use crate::steps::StepError;

#[derive(Debug, Clone)]
pub struct Rejudged {
    pub disk: ScannedDisk,
    pub fingerprint: Fingerprint,
    pub disk_guid: String,
}

fn changed(reason: FailureReason) -> StepError {
    StepError::new(ErrorCode::DiskChanged, DiskEffect::Untouched).because(reason)
}

fn changed_by(line: String) -> StepError {
    StepError::new(ErrorCode::DiskChanged, DiskEffect::Untouched).with_line(line)
}

pub async fn rejudge_beside<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
    plan: &Plan,
    chosen: &ChosenDisk,
) -> Result<Rejudged, StepError> {
    let beside = plan
        .body
        .beside
        .as_ref()
        .ok_or_else(|| changed(FailureReason::NotThisPlan))?;
    let (scan, survey) = scan_filled(ctx, state).await.map_err(|error| {
        StepError::new(ErrorCode::ToolFailed, DiskEffect::Untouched)
            .because(FailureReason::ScanFailed)
            .with_line(error.to_string())
    })?;
    let (index, disk) = scan
        .find_again(&chosen.id, chosen.sequence, Some(&plan.body.path))
        .ok_or_else(|| changed(FailureReason::DiskGone))?;
    let surveyed = &survey.disks[index];
    let reading = (disk.clone(), ctx.system.clone(), Arc::clone(&ctx.disks));
    let fingerprint =
        tokio::task::spawn_blocking(move || reading.2.fingerprint(&reading.0, &reading.1))
            .await
            .map_err(|_| StepError::new(ErrorCode::Cancelled, DiskEffect::Untouched))?
            .map_err(|error| changed_by(error.to_string()))?;
    judge_again(disk, surveyed, &survey, state, plan, beside.shrink.as_ref())?;
    if boot_place(surveyed) != beside.boot {
        return Err(changed(FailureReason::TableChanged));
    }
    if digest_of(&plan.body, &fingerprint) != plan.digest {
        return Err(changed(FailureReason::TableChanged));
    }
    Ok(Rejudged {
        disk: disk.clone(),
        fingerprint,
        disk_guid: surveyed.disk_guid.clone(),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate input of one call and no subset of them is passed around together"
)]
fn judge_again(
    disk: &ScannedDisk,
    surveyed: &DiskSurvey,
    survey: &Survey,
    state: &BesideState,
    plan: &Plan,
    shrink: Option<&PlannedShrink>,
) -> Result<(), StepError> {
    if let Some(why) = disk_refusal(disk, surveyed, survey) {
        return Err(changed_by(format!("{why:?}")));
    }
    let Some(shrink) = shrink else {
        return free_space_still_offered(surveyed, plan);
    };
    let facts = shrink_judgement(disk, surveyed, survey, state, shrink.partition)
        .map_err(|why| changed_by(format!("{why:?}")))?;
    let part = surveyed
        .part(shrink.partition)
        .ok_or_else(|| changed(FailureReason::TableChanged))?;
    let unchanged = part.partuuid == shrink.partuuid
        && part.start_bytes == shrink.start_bytes
        && part.size_bytes == shrink.old_size_bytes
        && facts.checked_superblock == shrink.checked_superblock
        && (facts.min_keep..=facts.max_keep).contains(&shrink.new_size_bytes);
    if facts.needs_check || !unchanged {
        return Err(changed(FailureReason::FilesystemSize));
    }
    Ok(())
}

fn free_space_still_offered(surveyed: &DiskSurvey, plan: &Plan) -> Result<(), StepError> {
    let first = plan
        .body
        .partitions
        .iter()
        .map(|partition| partition.start_bytes)
        .min()
        .ok_or_else(|| changed(FailureReason::NotThisPlan))?;
    let end = plan
        .body
        .partitions
        .iter()
        .map(|partition| partition.start_bytes + partition.size_bytes)
        .max()
        .unwrap_or(first);
    let offered = surveyed.regions.iter().any(|region: &Region| {
        region.start_bytes == first
            && round_down_mib(region.start_bytes + region.size_bytes) == end
            && free_space_refusal(*region).is_none()
    });
    if offered {
        Ok(())
    } else {
        Err(changed(FailureReason::TableChanged))
    }
}
