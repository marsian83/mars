use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::Plan;
use mars_install_proto::PlannedShrink;
use mars_install_proto::Progress;

use super::StepContext;
use super::StepError;
use super::beside_disk::scanned_disk_now;
use super::disk_ledger::DiskLedger;
use super::disk_ledger::DiskWork;
use super::shrink_fs;
use super::shrink_fs::FsNow;
use super::shrink_guard::checked_only_effect;
use super::shrink_guard::cut_short;
use super::shrink_guard::neighbour_unverified;
use super::shrink_guard::power_error;
use super::shrink_guard::write_phase;
use super::shrink_table;
use super::shrink_table::TableShows;
use super::write_image::noting_cleanup;
use crate::devices::Devices;
use crate::journal::InstallMode;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::plan::BesideState;
use crate::plan::ChosenDisk;
use crate::plan::rejudge_beside;
use crate::runner::Runner;
use crate::scan::mains_power;
use crate::scan::ntfs::DirtyFlag;
use crate::state::ProgressSink;
use crate::table::Gpt;
use crate::units::MIB;

const STAGES: u64 = 6;

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate input of one call and no subset of them is passed around together"
)]
pub async fn shrink_neighbour<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
    plan: &Plan,
    chosen: &ChosenDisk,
    record: &NvramRecord,
    ledger: &mut DiskLedger,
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
        });
    };
    let untouched = DiskEffect::Untouched;
    if record.mode != InstallMode::Beside || record.shrink.as_ref() != Some(shrink) {
        return Err(
            StepError::new(ErrorCode::DiskChanged, untouched).because(FailureReason::NotThisPlan)
        );
    }
    plan_is_sane(shrink)?;
    mains_power(&ctx.system.power_supplies)
        .map_err(|refusal| power_error(&refusal, DiskEffect::Untouched))?;
    let disk = scanned_disk_now(ctx, plan, chosen, &untouched).await?;
    let sector = disk.view.logical_sector_bytes;
    let disk_path = disk.view.path.as_str();
    let gpt_before = shrink_table::read_gpt(ctx, disk_path, &untouched).await?;
    if !shrink_table::is_as_found(&gpt_before, shrink, sector) {
        return Err(
            StepError::new(ErrorCode::DiskChanged, untouched).because(FailureReason::TableChanged)
        );
    }
    let fs_before = shrink_fs::read_now(ctx, shrink, DirtyFlag::Refused, &untouched).await?;
    write_phase(ctx, record, Phase::ShrinkPlanned, &untouched).await?;
    report(1);
    rejudge_beside(ctx, state, plan, chosen).await?;
    report(2);
    shrink_filesystem(ctx, shrink, record, &fs_before, ledger).await?;
    report(3);
    let table = TableEdit {
        shrink,
        gpt_before: &gpt_before,
        disk_path,
        sector,
    };
    edit_table(ctx, &table, ledger).await?;
    report(4);
    shrink_fs::still_reads(ctx, shrink, &fs_before, &neighbour_unverified(shrink)).await?;
    write_phase(ctx, record, Phase::ShrinkDone, &DiskEffect::Untouched).await?;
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
            StepError::new(ErrorCode::DiskChanged, DiskEffect::Untouched)
                .because(FailureReason::NotThisPlan),
        )
    }
}

async fn shrink_filesystem<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    shrink: &PlannedShrink,
    record: &NvramRecord,
    fs_before: &FsNow,
    ledger: &mut DiskLedger,
) -> Result<(), StepError> {
    mains_power(&ctx.system.power_supplies)
        .map_err(|refusal| power_error(&refusal, DiskEffect::Untouched))?;
    shrink_fs::prepare(ctx, shrink, fs_before).await?;
    let stamped = if fs_before.block_bytes.is_some() {
        checked_only_effect()
    } else {
        DiskEffect::Untouched
    };
    write_phase(ctx, record, Phase::ShrinkRunning, &stamped).await?;
    shrink_fs::run(ctx, shrink, fs_before).await?;
    let cut = cut_short();
    let after = shrink_fs::read_now(ctx, shrink, DirtyFlag::SetByOurResize, &cut).await?;
    if !shrink_fs::at_target(shrink, after.bytes) {
        return Err(
            StepError::new(ErrorCode::VerifyFailed, cut).because(FailureReason::FilesystemSize)
        );
    }
    ledger.record(DiskWork::FilesystemShrunk {
        partuuid: shrink.partuuid.clone(),
        from_bytes: fs_before.bytes,
        to_bytes: after.bytes,
    });
    write_phase(ctx, record, Phase::ShrinkFsDone, &checked_only_effect()).await
}

struct TableEdit<'plan> {
    shrink: &'plan PlannedShrink,
    gpt_before: &'plan Gpt,
    disk_path: &'plan str,
    sector: u64,
}

async fn edit_table<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    table: &TableEdit<'_>,
    ledger: &mut DiskLedger,
) -> Result<(), StepError> {
    let TableEdit {
        shrink,
        gpt_before,
        disk_path,
        sector,
    } = *table;
    let cut = cut_short();
    let edited = shrink_table::edit(ctx, shrink, disk_path, sector, &cut).await;
    let read = shrink_table::read_gpt(ctx, disk_path, &cut).await;
    let shows = read.as_ref().map_or(TableShows::Neither, |gpt| {
        shrink_table::shows(gpt, shrink, sector)
    });
    if shows == TableShows::Shrunk {
        ledger.record(DiskWork::Shrunk(shrink.clone()));
    }
    let in_flight = match shows {
        TableShows::Shrunk => DiskEffect::Untouched,
        TableShows::AsFound => checked_only_effect(),
        TableShows::Neither => cut,
    };
    let gpt_after = match (edited, read) {
        (Ok(()), Ok(gpt)) => gpt,
        (Err(error), read) => {
            let noted = noting_cleanup(error, read.map(drop));
            return Err(StepError {
                disk_effect: in_flight,
                ..noted
            });
        }
        (Ok(()), Err(error)) => return Err(error),
    };
    shrink_table::verify(gpt_before, &gpt_after, shrink, sector).map_err(|why| {
        StepError::new(ErrorCode::VerifyFailed, in_flight)
            .because(FailureReason::ReadBackDiffers)
            .with_line(why)
    })
}
