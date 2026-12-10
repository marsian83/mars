use mars_install_proto::DiskEffect;
use mars_install_proto::Plan;
use mars_install_proto::PlannedShrink;
use mars_install_proto::Progress;

use super::StepContext;
use super::StepError;
use super::StepErrorCode;
use super::beside_disk::scanned_disk_now;
use super::shrink_fs;
use super::shrink_fs::FsNow;
use super::shrink_guard::checked_only_effect;
use super::shrink_guard::cut_effect;
use super::shrink_guard::power_error;
use super::shrink_guard::shrunk_effect;
use super::shrink_guard::write_phase;
use super::shrink_table;
use super::shrink_table::TableState;
use crate::devices::Devices;
use crate::journal::InstallMode;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::plan::BesideState;
use crate::plan::ChosenDisk;
use crate::plan::rejudge_beside;
use crate::runner::Runner;
use crate::scan::mains_power;
use crate::state::ProgressSink;
use crate::table::Gpt;
use crate::units::MIB;

const STAGES: u64 = 6;

pub async fn shrink_neighbour<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
    plan: &Plan,
    chosen: &ChosenDisk,
    record: &NvramRecord,
    progress: ProgressSink<'_>,
) -> Result<(), StepError> {
    let Some(shrink) = plan
        .body
        .beside
        .as_ref()
        .and_then(|beside| beside.shrink.as_ref())
    else {
        return Ok(());
    };
    let report = |done: u64| {
        progress(Progress {
            done,
            total: STAGES,
        })
    };
    let untouched = DiskEffect::Untouched;
    if record.mode != InstallMode::Beside || record.shrink.as_ref() != Some(shrink) {
        return Err(StepError::new(StepErrorCode::DiskChanged, untouched)
            .about("the journal variable is not this plan's".to_owned()));
    }
    plan_is_sane(shrink)?;
    mains_power(&ctx.system.power_supplies)
        .map_err(|refusal| power_error(&refusal, DiskEffect::Untouched))?;
    let disk = scanned_disk_now(ctx, plan, chosen, &untouched).await?;
    let sector = disk.view.logical_sector_bytes;
    let disk_path = disk.view.path.as_str();
    let gpt_before = shrink_table::read_gpt(ctx, disk_path, &untouched).await?;
    let table = shrink_table::state_of(&gpt_before, shrink, sector).ok_or_else(|| {
        StepError::new(StepErrorCode::DiskChanged, DiskEffect::Untouched)
            .about("the partition is not where the plan found it".to_owned())
    })?;
    let fs_before = shrink_fs::read_now(ctx, shrink, &untouched).await?;
    let fs_done = shrink_fs::at_target(shrink, fs_before.bytes);
    if table == TableState::New && !fs_done {
        return Err(
            StepError::new(StepErrorCode::VerifyFailed, cut_effect(false))
                .about("the partition is smaller than the filesystem in it".to_owned()),
        );
    }
    let first = if fs_done {
        Phase::ShrinkFsDone
    } else {
        Phase::ShrinkPlanned
    };
    write_phase(ctx, record, first, &untouched)?;
    report(1);
    if !fs_done {
        rejudge_beside(ctx, state, plan, chosen).await?;
    }
    report(2);
    if !fs_done {
        shrink_filesystem(ctx, shrink, record, &fs_before).await?;
    }
    report(3);
    if table == TableState::Old {
        shrink_table::edit(ctx, shrink, disk_path, sector, &shrunk_effect(shrink)).await?;
    }
    report(4);
    verify(ctx, shrink, &gpt_before, &fs_before, disk_path, sector).await?;
    write_phase(ctx, record, Phase::ShrinkDone, &shrunk_effect(shrink))?;
    report(STAGES);
    Ok(())
}

fn plan_is_sane(shrink: &PlannedShrink) -> Result<(), StepError> {
    let sane = shrink.new_fs_bytes > 0
        && shrink.new_fs_bytes <= shrink.new_size_bytes
        && shrink.new_size_bytes < shrink.old_size_bytes
        && shrink.new_size_bytes.is_multiple_of(MIB)
        && shrink.start_bytes.is_multiple_of(MIB);
    if sane {
        Ok(())
    } else {
        Err(
            StepError::new(StepErrorCode::DiskChanged, DiskEffect::Untouched)
                .about("the planned shrink does not make sense".to_owned()),
        )
    }
}

async fn shrink_filesystem<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    shrink: &PlannedShrink,
    record: &NvramRecord,
    fs_before: &FsNow,
) -> Result<(), StepError> {
    mains_power(&ctx.system.power_supplies)
        .map_err(|refusal| power_error(&refusal, DiskEffect::Untouched))?;
    shrink_fs::prepare(ctx, shrink, fs_before).await?;
    let stamped = if fs_before.block_bytes.is_some() {
        checked_only_effect()
    } else {
        DiskEffect::Untouched
    };
    write_phase(ctx, record, Phase::ShrinkChecked, &stamped)?;
    write_phase(ctx, record, Phase::ShrinkRunning, &stamped)?;
    shrink_fs::run(ctx, shrink, fs_before).await?;
    let after = shrink_fs::read_now(ctx, shrink, &cut_effect(false)).await?;
    if !shrink_fs::at_target(shrink, after.bytes) {
        return Err(
            StepError::new(StepErrorCode::VerifyFailed, cut_effect(false))
                .about("the filesystem is not at the planned size after the resize".to_owned()),
        );
    }
    write_phase(ctx, record, Phase::ShrinkFsDone, &shrunk_effect(shrink))
}

async fn verify<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    shrink: &PlannedShrink,
    gpt_before: &Gpt,
    fs_before: &FsNow,
    disk_path: &str,
    sector: u64,
) -> Result<(), StepError> {
    let effect = cut_effect(true);
    let gpt_after = shrink_table::read_gpt(ctx, disk_path, &effect).await?;
    shrink_table::verify(gpt_before, &gpt_after, shrink, sector)
        .map_err(|why| StepError::new(StepErrorCode::VerifyFailed, effect.clone()).about(why))?;
    if shrink_table::state_of(&gpt_after, shrink, sector) != Some(TableState::New) {
        return Err(StepError::new(StepErrorCode::VerifyFailed, effect)
            .about("the partition does not end at the planned place".to_owned()));
    }
    shrink_fs::still_reads(ctx, shrink, fs_before, &shrunk_effect(shrink)).await
}
