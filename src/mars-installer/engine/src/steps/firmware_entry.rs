use std::time::Duration;

use mars_efi::BootNumber;
use mars_efi::Change;
use mars_efi::Difference;
use mars_efi::FirmwareSnapshot;
use mars_efi::OurEntry;
use mars_efi::Restore;
use mars_efi::differences;

use super::StepContext;
use super::StepError;
use super::StepErrorCode;
use super::failure::complete_but_not_started;
use super::failure::erased_and_unfinished;
use super::nodes;
use super::preflight::snapshot_now;
use super::tool;
use crate::devices::Devices;
use crate::journal::DiskJournal;
use crate::journal::JournalError;
use crate::journal::Phase;
use crate::journal::StepName;
use crate::runner::Runner;
use crate::runner::ToolCall;

pub const LOADER_PATH: &str = r"\EFI\systemd\systemd-bootx64.efi";
pub const ENTRY_LABEL: &str = "Mars";
const EFIBOOTMGR: &str = "/usr/bin/efibootmgr";
const EFIBOOTMGR_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub enum FirmwareEntry {
    Added(BootNumber),
    Reused(BootNumber),
    RemovablePathOnly { refused: StepError },
}

struct NotWritten {
    created: Option<BootNumber>,
    refused: StepError,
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
            StepError::new(StepErrorCode::VerifyFailed, erased_and_unfinished())
                .about("the firmware entry waits for every post-install check".to_owned()),
        );
    }
    let ours = OurEntry {
        esp_partuuid: esp_partuuid
            .parse()
            .map_err(|_| refused(&format!("{esp_partuuid} is not a PARTUUID")))?,
        loader_path: LOADER_PATH.to_owned(),
        label: ENTRY_LABEL.to_owned(),
    };
    let esp = nodes::partition_by_partuuid(&ctx.system, esp_partuuid)
        .map_err(|error| refused(&format!("finding our ESP: {error}")))?;
    let before = firmware_now(ctx).await?;
    let mut record = journal.record().clone();
    record.firmware = Some(before.clone());
    record.phase = Phase::EntryWriting;
    journal
        .replace_record(record)
        .await
        .map_err(journal_failed)?;
    let disk = format!("/dev/{}", esp.disk_kernel_name);
    match write_entry(ctx, &before, &ours, &disk, esp.number).await {
        Ok(entry) => {
            journal
                .finish(StepName::FirmwareEntry, Phase::EntryWritten)
                .await
                .map_err(journal_failed)?;
            Ok(entry)
        }
        Err(not_written) => {
            restore(ctx, &before, not_written.created, &ours).await?;
            journal
                .set_phase(Phase::Checked)
                .await
                .map_err(journal_failed)?;
            Ok(FirmwareEntry::RemovablePathOnly {
                refused: not_written.refused,
            })
        }
    }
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
) -> Result<FirmwareEntry, NotWritten> {
    let reusable = before.entries.keys().copied().find(|number| {
        before
            .option(*number)
            .is_some_and(|option| ours.starts_our_loader(&option))
    });
    let (number, created) = match reusable {
        Some(number) => (number, None),
        None => {
            let number = create_entry(ctx, before, ours, disk, partition).await?;
            (number, Some(number))
        }
    };
    let not_written = |why| NotWritten {
        created,
        refused: why,
    };
    let now = firmware_now(ctx).await.map_err(not_written)?;
    let rest = now
        .order()
        .map_err(|error| not_written(refused(&error.to_string())))?;
    let order: Vec<String> = [number]
        .into_iter()
        .chain(rest.into_iter().filter(|other| *other != number))
        .map(|entry| entry.to_string())
        .collect();
    efibootmgr(ctx, &["--bootorder", &order.join(",")])
        .await
        .map_err(not_written)?;
    efibootmgr(ctx, &["--bootnext", &number.to_string()])
        .await
        .map_err(not_written)?;
    let after = firmware_now(ctx).await.map_err(not_written)?;
    check_written(before, &after, number, ours).map_err(not_written)?;
    Ok(match created {
        Some(number) => FirmwareEntry::Added(number),
        None => FirmwareEntry::Reused(number),
    })
}

async fn create_entry<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    before: &FirmwareSnapshot,
    ours: &OurEntry,
    disk: &str,
    partition: u32,
) -> Result<BootNumber, NotWritten> {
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
    let after = firmware_now(ctx).await.map_err(|why| NotWritten {
        created: None,
        refused: why,
    })?;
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
    match (creating, new_ours.as_slice()) {
        (Ok(()), [number]) => Ok(*number),
        (Ok(()), _) => Err(NotWritten {
            created: new_ours.first().copied(),
            refused: refused("efibootmgr did not leave exactly one new Mars entry"),
        }),
        (Err(why), _) => Err(NotWritten {
            created: new_ours.first().copied(),
            refused: why,
        }),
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
        .is_some_and(|option| option.is_active() && ours.starts_our_loader(&option));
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
    created: Option<BootNumber>,
    ours: &OurEntry,
) -> Result<(), StepError> {
    let now = firmware_now(ctx).await?;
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
    StepError::new(StepErrorCode::FirmwareRefused, complete_but_not_started())
        .about(what.to_owned())
}

fn journal_failed(error: JournalError) -> StepError {
    StepError::new(StepErrorCode::ToolFailed, complete_but_not_started()).about(error.to_string())
}
