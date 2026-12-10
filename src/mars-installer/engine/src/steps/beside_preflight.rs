use mars_install_proto::BesidePlan;
use mars_install_proto::DiskEffect;
use mars_install_proto::Plan;

use super::Prepared;
use super::StepContext;
use super::StepError;
use super::StepErrorCode;
use super::preflight::ConfirmedWholeDisk;
use super::preflight::hold_inhibitor;
use super::preflight::make_writable;
use super::preflight::nvram_writes_work;
use super::preflight::snapshot_now;
use super::preflight::untouched;
use super::shrink_guard::power_error;
use super::shrink_table;
use crate::devices::Devices;
use crate::journal::InstallId;
use crate::journal::InstallMode;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::journal::RecordedPartition;
use crate::plan::BesideState;
use crate::plan::ChosenDisk;
use crate::plan::rejudge_beside;
use crate::runner::Runner;
use crate::scan::ScannedDisk;
use crate::scan::mains_power;
use crate::table::GptEntry;

pub async fn preflight_beside<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
    plan: &Plan,
    chosen: &ChosenDisk,
) -> Result<Prepared, StepError> {
    let Some(beside) = plan.body.beside.as_ref() else {
        return Err(untouched(
            StepErrorCode::DiskChanged,
            "a whole-disk plan is prepared by preflight",
        ));
    };
    let judged = rejudge_beside(ctx, state, plan, chosen).await?;
    let disk = judged.disk;
    let kept = kept_entries(ctx, &disk, beside).await?;
    nvram_writes_work(&*ctx.efivars)
        .map_err(|error| untouched(StepErrorCode::FirmwareRefused, &error.to_string()))?;
    if beside.shrink.is_some() {
        mains_power(&ctx.system.power_supplies)
            .map_err(|refusal| power_error(&refusal, DiskEffect::Untouched))?;
    }
    let inhibitor = hold_inhibitor(ctx).await?;
    let firmware = snapshot_now(&ctx.efivars).await?;
    make_writable(ctx, &disk.view.path).await?;
    if let Some(shrink) = &beside.shrink {
        make_writable(ctx, &shrink.path).await?;
    }
    let record = NvramRecord {
        install_id: InstallId::random(),
        disk_guid: judged.disk_guid,
        mode: InstallMode::Beside,
        phase: Phase::Preflight,
        shrink: beside.shrink.clone(),
        partitions: plan.body.partitions.iter().map(RecordedPartition::from).collect(),
    };
    record
        .write(&*ctx.efivars)
        .await
        .map_err(|error| untouched(StepErrorCode::FirmwareRefused, &error.to_string()))?;
    let read_back = NvramRecord::read(&*ctx.efivars)
        .map_err(|error| untouched(StepErrorCode::FirmwareRefused, &error.to_string()))?;
    if read_back.as_ref() != Some(&record) {
        return Err(untouched(
            StepErrorCode::FirmwareRefused,
            "the journal variable reads back different",
        ));
    }
    Ok(Prepared {
        target: ConfirmedWholeDisk::of(disk),
        install_id: record.install_id.clone(),
        firmware,
        inhibitor,
        record: Some(record),
        kept,
    })
}

async fn kept_entries<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    disk: &ScannedDisk,
    beside: &BesidePlan,
) -> Result<Vec<GptEntry>, StepError> {
    let gpt = shrink_table::read_gpt(ctx, &disk.view.path, &DiskEffect::Untouched).await?;
    let sector = disk.view.logical_sector_bytes;
    let each_kept_is_there = beside.kept.iter().all(|kept| {
        gpt.entries.iter().any(|entry| {
            Some(entry.number) == kept.number
                && entry.first_lba.checked_mul(sector) == Some(kept.start_bytes)
        })
    });
    if gpt.entries.len() == beside.kept.len() && each_kept_is_there {
        Ok(gpt.entries)
    } else {
        Err(untouched(
            StepErrorCode::DiskChanged,
            "the partitions on the disk are not the ones the plan keeps",
        ))
    }
}
