use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;

use super::StepContext;
use super::StepError;
use super::beside_disk::scanned_disk_at;
use super::disk_ledger::DiskLedger;
use super::disk_ledger::DiskWork;
use super::disk_ledger::NOTHING_IN_FLIGHT;
use super::esp_windows;
use super::esp_windows::WindowsEsp;
use super::firmware_entry;
use super::sfdisk;
use super::shrink_table::read_gpt;
use super::write_image::noting_cleanup;
use crate::devices::Devices;
use crate::journal::RecordedPartition;
use crate::plan::ChosenDisk;
use crate::runner::Runner;
use crate::table::Gpt;
use crate::table::GptEntry;

pub async fn undo_beside<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    ledger: &mut DiskLedger,
    disk_path: &str,
    chosen: &ChosenDisk,
) -> Result<DiskEffect, StepError> {
    if let Some((number, esp_partuuid)) = ledger.firmware_entry() {
        let entry = DiskWork::FirmwareEntry {
            number,
            esp_partuuid: esp_partuuid.to_owned(),
        };
        let removal = firmware_entry::remove_our_entry(ctx, number, esp_partuuid)
            .await
            .map_err(|error| ledger.left(error))?;
        ledger.settle(&entry, removal);
    }
    if let Some(written) = ledger.windows_esp().cloned() {
        let esp = WindowsEsp {
            partuuid: written.partuuid.clone(),
            disk_path: disk_path.to_owned(),
        };
        let removal = esp_windows::remove_ours_from_windows_esp(ctx, &esp, &written)
            .await
            .map_err(|error| ledger.left(error))?;
        ledger.settle(&DiskWork::EspFiles(written), removal);
    }
    remove_created(ctx, ledger, disk_path, chosen).await?;
    Ok(ledger.effect())
}

async fn remove_created<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    ledger: &mut DiskLedger,
    disk_path: &str,
    chosen: &ChosenDisk,
) -> Result<(), StepError> {
    if ledger.created().is_empty() {
        return Ok(());
    }
    let shrink_target = ledger.shrunk().map(|shrink| shrink.path.clone());
    let sector = scanned_disk_at(
        ctx,
        disk_path,
        shrink_target.as_deref(),
        chosen,
        &NOTHING_IN_FLIGHT,
    )
    .await
    .map_err(|error| ledger.left(error))?
    .view
    .logical_sector_bytes;
    let before = read_gpt(ctx, disk_path, &NOTHING_IN_FLIGHT)
        .await
        .map_err(|error| ledger.left(error))?;
    let present = present_on_disk(ledger, &before, sector)?;
    let deleted = delete_each(ctx, disk_path, &present).await;
    let read = read_gpt(ctx, disk_path, &NOTHING_IN_FLIGHT).await;
    let after = match (deleted, read) {
        (Ok(()), Ok(after)) => after,
        (Ok(()), Err(error)) => return Err(ledger.left(error)),
        (Err(error), read) => {
            if let Ok(after) = &read {
                forget_deleted(ledger, &present, after);
            }
            return Err(ledger.left(noting_cleanup(error, read.map(drop))));
        }
    };
    forget_deleted(ledger, &present, &after);
    let kept: Vec<&GptEntry> = before
        .entries
        .iter()
        .filter(|entry| !present.iter().any(|ours| holds(entry, ours)))
        .collect();
    if after.entries.iter().collect::<Vec<_>>() != kept {
        return Err(ledger.left(
            StepError::new(ErrorCode::VerifyFailed, NOTHING_IN_FLIGHT)
                .because(FailureReason::ReadBackDiffers),
        ));
    }
    if present.is_empty() {
        return Ok(());
    }
    sfdisk::tell_kernel(&ctx.runner, disk_path, &NOTHING_IN_FLIGHT)
        .await
        .map_err(|error| ledger.left(error))
}

async fn delete_each<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    disk_path: &str,
    present: &[RecordedPartition],
) -> Result<(), StepError> {
    for recorded in present {
        sfdisk::delete_partition(&ctx.runner, disk_path, recorded.number, &NOTHING_IN_FLIGHT)
            .await?;
    }
    Ok(())
}

fn present_on_disk(
    ledger: &mut DiskLedger,
    gpt: &Gpt,
    sector: u64,
) -> Result<Vec<RecordedPartition>, StepError> {
    let mut present = Vec::new();
    for recorded in ledger.created() {
        let Some(entry) = gpt.entries.iter().find(|entry| holds(entry, &recorded)) else {
            ledger.never_made(&DiskWork::PartitionCreated(recorded));
            continue;
        };
        let same = entry.number == recorded.number
            && entry.first_lba * sector == recorded.start_bytes
            && (entry.last_lba + 1) * sector == recorded.start_bytes + recorded.size_bytes;
        if !same {
            return Err(ledger.left(
                StepError::new(ErrorCode::DiskChanged, NOTHING_IN_FLIGHT)
                    .because(FailureReason::TableChanged),
            ));
        }
        present.push(recorded);
    }
    Ok(present)
}

fn forget_deleted(ledger: &mut DiskLedger, present: &[RecordedPartition], after: &Gpt) {
    for recorded in present {
        if !after.entries.iter().any(|entry| holds(entry, recorded)) {
            ledger.undone(&DiskWork::PartitionCreated(recorded.clone()));
        }
    }
}

fn holds(entry: &GptEntry, recorded: &RecordedPartition) -> bool {
    entry.unique_guid.matches_text(&recorded.partuuid)
}
