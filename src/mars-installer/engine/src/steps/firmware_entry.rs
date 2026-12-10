use std::time::Duration;

use mars_efi::BootNumber;
use mars_efi::Change;
use mars_efi::Difference;
use mars_efi::FirmwareSnapshot;
use mars_efi::OurEntry;
use mars_efi::Restore;
use mars_efi::differences;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;

use super::StepContext;
use super::StepError;
use super::disk_ledger::Removal;
use super::failure::complete_but_not_started;
use super::failure::startup_order_may_have_changed;
use super::nodes;
use super::preflight::snapshot_now;
use super::tool;
use crate::devices::Devices;
use crate::journal::DiskJournal;
use crate::journal::JournalError;
use crate::journal::Phase;
use crate::journal::StepName;
use crate::runner::EFIBOOTMGR;
use crate::runner::Runner;
use crate::runner::ToolCall;

pub const LOADER_PATH: &str = r"\EFI\systemd\systemd-bootx64.efi";
pub const ENTRY_LABEL: &str = "Mars";
const EFIBOOTMGR_TIMEOUT: Duration = Duration::from_mins(1);

#[derive(Debug)]
pub enum FirmwareEntry {
    Added(BootNumber),
    Reused(BootNumber),
    RemovablePathOnly { refused: StepError },
}

pub async fn add_firmware_entry<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    journal: &mut DiskJournal,
    esp_partuuid: &str,
) -> Result<FirmwareEntry, StepError> {
    let checks_passed = matches!(
        journal.record().phase,
        Phase::Checked | Phase::EntryWriting | Phase::EntryWritten
    );
    if !checks_passed {
        return Err(
            StepError::new(ErrorCode::VerifyFailed, DiskEffect::Untouched)
                .because(FailureReason::FirmwareEntryBeforeChecks),
        );
    }
    let ours = our_entry(esp_partuuid)?;
    let esp = nodes::partition_by_partuuid(&ctx.system, esp_partuuid)
        .map_err(|error| refused(&format!("finding our ESP: {error}")))?;
    let first = snapshot_of_first_attempt(ctx, journal).await?;
    let before = firmware_without_ours(ctx, &first, &ours).await?;
    let disk = format!("/dev/{}", esp.disk_kernel_name);
    match write_entry(ctx, &before, &ours, &disk, esp.number).await {
        Ok(entry) => {
            journal
                .finish(StepName::FirmwareEntry, Phase::EntryWritten)
                .await
                .map_err(|error| journal_failed(&error))?;
            Ok(entry)
        }
        Err(not_written) => {
            restore(ctx, &before, &ours).await.map_err(restore_failed)?;
            journal
                .set_phase(Phase::Checked)
                .await
                .map_err(|error| journal_failed(&error))?;
            Ok(FirmwareEntry::RemovablePathOnly {
                refused: not_written,
            })
        }
    }
}

async fn snapshot_of_first_attempt<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    journal: &mut DiskJournal,
) -> Result<FirmwareSnapshot, StepError> {
    let record = journal.record();
    if let (Phase::EntryWriting, Some(first)) = (record.phase, &record.firmware) {
        return Ok(first.clone());
    }
    let before = firmware_now(ctx).await?;
    let mut record = record.clone();
    record.firmware = Some(before.clone());
    record.phase = Phase::EntryWriting;
    journal
        .replace_record(record)
        .await
        .map_err(|error| journal_failed(&error))?;
    Ok(before)
}

fn our_entry(esp_partuuid: &str) -> Result<OurEntry, StepError> {
    Ok(OurEntry {
        esp_partuuid: esp_partuuid
            .parse()
            .map_err(|_| refused(&format!("{esp_partuuid} is not a PARTUUID")))?,
        loader_path: LOADER_PATH.to_owned(),
        label: ENTRY_LABEL.to_owned(),
    })
}

async fn firmware_without_ours<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    first: &FirmwareSnapshot,
    ours: &OurEntry,
) -> Result<FirmwareSnapshot, StepError> {
    let fresh = firmware_now(ctx).await?;
    match ours_added_since(first, &fresh, ours) {
        Some(number) => fresh
            .without_entry(number)
            .map_err(|error| refused(&error.to_string())),
        None => Ok(fresh),
    }
}

pub(crate) async fn remove_our_entry<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    number: Option<BootNumber>,
    esp_partuuid: &str,
) -> Result<Removal, StepError> {
    let ours = our_entry(esp_partuuid)?;
    let now = firmware_now(ctx).await?;
    let is_ours = |number: BootNumber| {
        now.option(number)
            .is_some_and(|option| ours.is_ours(&option))
    };
    let found = match number {
        Some(number) => Some(number).filter(|number| is_ours(*number)),
        None => now.entries.keys().copied().find(|number| is_ours(*number)),
    };
    let Some(number) = found else {
        return Ok(Removal::NothingThere);
    };
    let before = now
        .without_entry(number)
        .map_err(|error| refused(&error.to_string()))?;
    restore(ctx, &before, &ours).await.map_err(restore_failed)?;
    Ok(Removal::Removed)
}

fn ours_added_since(
    before: &FirmwareSnapshot,
    now: &FirmwareSnapshot,
    ours: &OurEntry,
) -> Option<BootNumber> {
    now.entries
        .keys()
        .copied()
        .filter(|number| !before.entries.contains_key(number))
        .find(|number| {
            now.option(*number)
                .is_some_and(|option| ours.is_ours(&option))
        })
}

pub async fn add_firmware_entry_on_shared_esp<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    journal: &mut DiskJournal,
    esp_partuuid: &str,
) -> Result<FirmwareEntry, StepError> {
    match add_firmware_entry(ctx, journal, esp_partuuid).await? {
        FirmwareEntry::RemovablePathOnly { refused } => Err(refused),
        entry => Ok(entry),
    }
}

async fn write_entry<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    before: &FirmwareSnapshot,
    ours: &OurEntry,
    disk: &str,
    partition: u32,
) -> Result<FirmwareEntry, StepError> {
    let current = firmware_now(ctx).await?;
    let reusable = current.entries.keys().copied().find(|number| {
        current
            .option(*number)
            .is_some_and(|option| ours.is_ours(&option))
    });
    let number = match reusable {
        Some(number) => number,
        None => create_entry(ctx, &current, ours, disk, partition).await?,
    };
    let now = firmware_now(ctx).await?;
    let rest = now.order().map_err(|error| refused(&error.to_string()))?;
    let order: Vec<String> = [number]
        .into_iter()
        .chain(rest.into_iter().filter(|other| *other != number))
        .map(|entry| entry.to_string())
        .collect();
    efibootmgr(ctx, &["--bootorder", &order.join(",")]).await?;
    efibootmgr(ctx, &["--bootnext", &number.to_string()]).await?;
    let after = firmware_now(ctx).await?;
    check_written(before, &after, number, ours)?;
    Ok(if before.entries.contains_key(&number) {
        FirmwareEntry::Reused(number)
    } else {
        FirmwareEntry::Added(number)
    })
}

async fn create_entry<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    before: &FirmwareSnapshot,
    ours: &OurEntry,
    disk: &str,
    partition: u32,
) -> Result<BootNumber, StepError> {
    let partition = partition.to_string();
    let creating = efibootmgr(
        ctx,
        &[
            "--create-only",
            "--disk",
            disk,
            "--part",
            &partition,
            "--loader",
            LOADER_PATH,
            "--label",
            ENTRY_LABEL,
        ],
    )
    .await;
    let after = firmware_now(ctx).await?;
    let new_ours: Vec<BootNumber> = after
        .entries
        .keys()
        .copied()
        .filter(|number| !before.entries.contains_key(number))
        .filter(|number| {
            after
                .option(*number)
                .is_some_and(|option| ours.is_ours(&option))
        })
        .collect();
    creating?;
    match new_ours.as_slice() {
        [number] => Ok(*number),
        _ => Err(refused(
            "efibootmgr did not leave exactly one new Mars entry",
        )),
    }
}

fn check_written(
    before: &FirmwareSnapshot,
    after: &FirmwareSnapshot,
    number: BootNumber,
    ours: &OurEntry,
) -> Result<(), StepError> {
    let entry_is_ours = after
        .option(number)
        .is_some_and(|option| option.is_active() && ours.is_ours(&option));
    let first = after.order().ok().and_then(|order| order.first().copied());
    let next = after.next().ok().flatten();
    let others_untouched = before
        .entries
        .iter()
        .all(|(other, variable)| after.entries.get(other) == Some(variable));
    if entry_is_ours && first == Some(number) && next == Some(number) && others_untouched {
        Ok(())
    } else {
        Err(refused(
            "the firmware's entries read back other than written",
        ))
    }
}

async fn restore<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    before: &FirmwareSnapshot,
    ours: &OurEntry,
) -> Result<(), StepError> {
    let now = firmware_now(ctx).await?;
    let created = ours_added_since(before, &now, ours);
    let steps = Restore::toward(before, &now, created, ours)
        .map_err(|error| refused(&error.to_string()))?;
    match &steps.boot_next {
        Change::Keep => {}
        Change::Set(number) => efibootmgr(ctx, &["--bootnext", &number.to_string()]).await?,
        Change::Delete => efibootmgr(ctx, &["--delete-bootnext"]).await?,
    }
    if let Some(number) = steps.delete_entry {
        efibootmgr(ctx, &["--bootnum", &number.to_string(), "--delete-bootnum"]).await?;
    }
    match &steps.boot_order {
        Change::Keep => {}
        Change::Set(order) => {
            let order: Vec<String> = order.iter().map(ToString::to_string).collect();
            efibootmgr(ctx, &["--bootorder", &order.join(",")]).await?;
        }
        Change::Delete => efibootmgr(ctx, &["--delete-bootorder"]).await?,
    }
    match &steps.timeout {
        Change::Keep => {}
        Change::Set(seconds) => efibootmgr(ctx, &["--timeout", &seconds.to_string()]).await?,
        Change::Delete => efibootmgr(ctx, &["--delete-timeout"]).await?,
    }
    let after = firmware_now(ctx).await?;
    let left = differences(before, &after, created).map_err(|error| refused(&error.to_string()))?;
    let unexpected = left.iter().any(|difference| match difference {
        Difference::CreatedStillThere(number) => steps.left_alone != Some(*number),
        _ => true,
    });
    if unexpected {
        Err(refused(&format!(
            "the firmware's entries did not all go back: {left:?}"
        )))
    } else {
        Ok(())
    }
}

async fn efibootmgr<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    args: &[&str],
) -> Result<(), StepError> {
    let call = ToolCall::write(EFIBOOTMGR, args, EFIBOOTMGR_TIMEOUT);
    tool::succeeded(&ctx.runner, &call, &complete_but_not_started()).await?;
    Ok(())
}

async fn firmware_now<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
) -> Result<FirmwareSnapshot, StepError> {
    snapshot_now(&ctx.efivars).await.map_err(|error| StepError {
        disk_effect: complete_but_not_started(),
        ..error
    })
}

fn refused(what: &str) -> StepError {
    StepError::new(ErrorCode::FirmwareRefused, complete_but_not_started()).with_line(what)
}

fn restore_failed(error: StepError) -> StepError {
    StepError {
        code: ErrorCode::FirmwareRestoreFailed,
        disk_effect: startup_order_may_have_changed(),
        ..error
    }
}

fn journal_failed(error: &JournalError) -> StepError {
    StepError::new(ErrorCode::ToolFailed, complete_but_not_started()).with_line(error.to_string())
}
