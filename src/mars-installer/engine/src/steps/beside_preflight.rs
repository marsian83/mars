use mars_efi::VariableStore;
use mars_install_proto::BesidePlan;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::InstallKind;
use mars_install_proto::Plan;

use super::Prepared;
use super::StepContext;
use super::StepError;
use super::disk_ledger::DiskLedger;
use super::nodes;
use super::preflight::ConfirmedWholeDisk;
use super::preflight::hold_inhibitor;
use super::preflight::make_writable;
use super::preflight::nvram_writes_work;
use super::preflight::snapshot_now;
use super::preflight::untouched;
use super::shrink_guard::power_error;
use super::shrink_table;
use super::write_image::noting_cleanup;
use crate::devices::Devices;
use crate::journal::InstallId;
use crate::journal::InstallMode;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::journal::RecordedPartition;
use crate::journal::Unreadable;
use crate::plan::BesideState;
use crate::plan::ChosenDisk;
use crate::plan::rejudge_beside;
use crate::runner::Runner;
use crate::scan::ScannedDisk;
use crate::scan::SystemView;
use crate::scan::mains_power;
use crate::table::GptEntry;

pub async fn preflight_beside<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
    plan: &Plan,
    chosen: &ChosenDisk,
) -> Result<Prepared, StepError> {
    let Some(beside) = plan.body.beside.as_ref() else {
        return Err(untouched(ErrorCode::DiskChanged).because(FailureReason::NotThisPlan));
    };
    let judged = rejudge_beside(ctx, state, plan, chosen).await?;
    let disk = judged.disk;
    let kept = kept_entries(ctx, &disk, beside).await?;
    no_other_install_recorded(&*ctx.efivars, &ctx.system)?;
    nvram_writes_work(&*ctx.efivars)
        .map_err(|error| untouched(ErrorCode::FirmwareRefused).with_line(error.to_string()))?;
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
        partitions: RecordedPartition::of_plan(&plan.body),
        esp: None,
        entry: None,
    };
    record
        .write(&*ctx.efivars)
        .await
        .map_err(|error| untouched(ErrorCode::FirmwareRefused).with_line(error.to_string()))?;
    let read_back = NvramRecord::read(&*ctx.efivars)
        .map_err(|error| untouched(ErrorCode::FirmwareRefused).with_line(error.to_string()))?;
    if read_back.as_ref() != Some(&record) {
        let refused = untouched(ErrorCode::FirmwareRefused).because(FailureReason::ReadBackDiffers);
        let forgotten = NvramRecord::forget(&*ctx.efivars, &record.install_id, Unreadable::Delete)
            .map_err(|error| untouched(ErrorCode::FirmwareRefused).with_line(error.to_string()));
        return Err(noting_cleanup(refused, forgotten));
    }
    Ok(Prepared {
        target: ConfirmedWholeDisk::of(disk),
        install_id: record.install_id.clone(),
        firmware,
        inhibitor: Some(inhibitor),
        record: Some(record),
        kept,
        ledger: DiskLedger::new(InstallKind::Beside),
    })
}

fn no_other_install_recorded(
    store: &dyn VariableStore,
    system: &SystemView,
) -> Result<(), StepError> {
    match NvramRecord::read(store) {
        Ok(None) => Ok(()),
        Ok(Some(other))
            if may_take_over(&other, |partuuid| {
                nodes::partition_by_partuuid(system, partuuid).is_ok()
            }) =>
        {
            Ok(())
        }
        Ok(Some(other)) => Err(untouched(ErrorCode::DiskChanged)
            .because(FailureReason::UnfinishedPending)
            .with_line(format!(
                "the firmware still records unfinished install {}",
                other.install_id
            ))),
        Err(error) => Err(untouched(ErrorCode::FirmwareRefused).with_line(error.to_string())),
    }
}

fn may_take_over(other: &NvramRecord, on_a_disk: impl Fn(&str) -> bool) -> bool {
    let shrink_cut_off = matches!(
        other.phase,
        Phase::ShrinkPlanned | Phase::ShrinkRunning | Phase::ShrinkFsDone
    );
    let ours_left = other
        .partitions
        .iter()
        .any(|partition| on_a_disk(&partition.partuuid));
    let boot_left = other.esp.is_some()
        || other.entry.is_some()
        || (other.phase >= Phase::EntryWriting && other.phase != Phase::Done);
    !shrink_cut_off && !ours_left && !boot_left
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
        Err(untouched(ErrorCode::DiskChanged).because(FailureReason::TableChanged))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(phase: Phase) -> NvramRecord {
        NvramRecord {
            install_id: InstallId::random(),
            disk_guid: "d0".to_owned(),
            mode: InstallMode::Beside,
            phase,
            shrink: None,
            partitions: vec![RecordedPartition {
                number: 5,
                partuuid: "b0".to_owned(),
                start_bytes: 1 << 30,
                size_bytes: 1 << 30,
            }],
            esp: None,
            entry: None,
        }
    }

    #[test]
    fn a_beside_install_undone_after_its_shrink_leaves_no_record_that_blocks_the_next() {
        let nowhere = |_: &str| false;
        for phase in [
            Phase::Preflight,
            Phase::ShrinkDone,
            Phase::PartitionsPlanned,
            Phase::Writing,
            Phase::Done,
        ] {
            assert!(may_take_over(&record(phase), nowhere), "{phase:?}");
        }
    }

    #[test]
    fn a_record_of_a_cut_off_shrink_or_of_anything_still_there_is_not() {
        let nowhere = |_: &str| false;
        for phase in [
            Phase::ShrinkPlanned,
            Phase::ShrinkRunning,
            Phase::ShrinkFsDone,
            Phase::EntryWriting,
            Phase::EntryWritten,
        ] {
            assert!(!may_take_over(&record(phase), nowhere), "{phase:?}");
        }
        assert!(!may_take_over(
            &record(Phase::PartitionsPlanned),
            |partuuid| { partuuid == "b0" }
        ));
        let with_entry = NvramRecord {
            entry: Some(7),
            ..record(Phase::Checked)
        };
        assert!(!may_take_over(&with_entry, nowhere));
    }
}
