use std::sync::Arc;

use mars_install_proto::Disk;
use mars_install_proto::DiskChange;
use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::FoundMars;
use mars_install_proto::PartitionRole;
use mars_install_proto::PlanBody;
use mars_install_proto::PlannedPartition;

use super::live_steps::LiveContext;
use super::tools::CRYPTSETUP;
use super::tools::QUICK;
use super::unfinished::SysPartition;
use super::unfinished::partitions_in_sysfs;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::scan;
use crate::steps::StepError;
use crate::steps::target::Encryption;
use crate::steps::target::EspPlace;
use crate::steps::target::InstalledDisk;
use crate::table::Gpt;
use crate::table::GptEntry;
use crate::table::TableKind;

const ROOT_NAME: &str = "mars-root";
const ESP_NAME: &str = "mars-efi";

pub(super) struct MarsDisk {
    pub(super) view: Disk,
    pub(super) root: SysPartition,
    pub(super) esp: SysPartition,
    pub(super) luks_uuid: Option<String>,
}

impl MarsDisk {
    pub(super) fn found(&self) -> FoundMars {
        FoundMars {
            disk: self.view.id.clone(),
            model: self.view.model.clone(),
            root_path: self.root.node.clone(),
            encrypted: self.luks_uuid.is_some(),
        }
    }
}

pub(super) fn untouched() -> DiskEffect {
    DiskEffect::Untouched
}

pub(super) fn refused(code: ErrorCode, what: String) -> StepError {
    StepError::new(code, untouched()).with_line(what)
}

pub(super) fn left_untouched(mut error: StepError) -> StepError {
    error.disk_effect = untouched();
    error
}

pub(super) fn also_changed(change: DiskChange) -> impl FnOnce(StepError) -> StepError {
    move |mut error| {
        let mut changes = match error.disk_effect {
            DiskEffect::ChangedSafely { changes } => changes,
            DiskEffect::Untouched | DiskEffect::RolledBack | DiskEffect::Unfinished { .. } => {
                Vec::new()
            }
        };
        changes.insert(0, change);
        error.disk_effect = DiskEffect::ChangedSafely { changes };
        error
    }
}

pub(super) fn startup_files_written(error: StepError) -> StepError {
    also_changed(DiskChange::StartupFilesWritten)(error)
}

pub(super) async fn all_mars(ctx: &LiveContext) -> Result<Vec<MarsDisk>, StepError> {
    let scanned = scan::scan(&ctx.runner, &ctx.devices, &ctx.system)
        .await
        .map_err(|error| {
            refused(
                ErrorCode::ToolFailed,
                format!("looking at the disks: {error}"),
            )
            .because(FailureReason::ScanFailed)
        })?;
    let mut found = Vec::new();
    for disk in scanned.disks {
        let kernel_name = disk.view.path.trim_start_matches("/dev/").to_owned();
        let partitions = partitions_in_sysfs(&ctx.system.sys.join("block").join(kernel_name));
        let named = |name: &str| {
            partitions
                .iter()
                .find(|partition| partition.name == name)
                .cloned()
        };
        let (Some(root), Some(esp)) = (named(ROOT_NAME), named(ESP_NAME)) else {
            continue;
        };
        let luks_uuid = luks_uuid(&ctx.runner, &root.node).await;
        found.push(MarsDisk {
            view: disk.view,
            root,
            esp,
            luks_uuid,
        });
    }
    Ok(found)
}

pub(super) async fn the_mars(ctx: &LiveContext, disk: &DiskId) -> Result<MarsDisk, StepError> {
    all_mars(ctx)
        .await?
        .into_iter()
        .find(|mars| mars.view.id == *disk)
        .ok_or_else(|| {
            StepError::new(ErrorCode::DiskChanged, untouched()).because(FailureReason::DiskGone)
        })
}

async fn luks_uuid<R: Runner>(runner: &R, node: &str) -> Option<String> {
    let call = ToolCall::new(CRYPTSETUP, &["luksUUID", node], QUICK);
    let output = runner.run(&call).await.ok()?;
    if !output.succeeded() {
        return None;
    }
    let uuid = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!uuid.is_empty()).then_some(uuid)
}

pub(super) async fn installed_disk(
    ctx: &LiveContext,
    mars: &MarsDisk,
) -> Result<(InstalledDisk, PlanBody), StepError> {
    let gpt = gpt_of(ctx, mars).await?;
    let sector = mars.view.logical_sector_bytes;
    let entry = |number: u32, role| {
        gpt.entries
            .iter()
            .find(|entry| entry.number == number)
            .map(|entry| planned(entry, role, sector))
            .ok_or_else(|| {
                refused(
                    ErrorCode::DiskChanged,
                    format!("partition {number} is not in the table"),
                )
                .because(FailureReason::TableChanged)
            })
    };
    let boot = entry(mars.esp.number, PartitionRole::Esp)?;
    let root = entry(mars.root.number, PartitionRole::Root)?;
    let kept: Vec<GptEntry> = gpt
        .entries
        .iter()
        .filter(|entry| entry.number != boot.number && entry.number != root.number)
        .cloned()
        .collect();
    let encryption = match &mars.luks_uuid {
        Some(uuid) => Encryption::Luks { uuid: uuid.clone() },
        None => Encryption::Off,
    };
    let plan = PlanBody {
        disk: mars.view.id.clone(),
        path: mars.view.path.clone(),
        model: mars.view.model.clone(),
        size_bytes: mars.view.size_bytes,
        typed_word: None,
        encrypt: mars.luks_uuid.is_some(),
        partitions: vec![boot.clone(), root.clone()],
        esp_volume_id: String::new(),
        luks_uuid: mars.luks_uuid.clone(),
        signature: None,
        lost: Vec::new(),
        beside: None,
    };
    let disk = InstalledDisk {
        disk_path: mars.view.path.clone(),
        logical_sector_bytes: sector,
        boot,
        root,
        encryption,
        esp: EspPlace::Ours,
        kept,
        shrink: None,
    };
    Ok((disk, plan))
}

async fn gpt_of(ctx: &LiveContext, mars: &MarsDisk) -> Result<Gpt, StepError> {
    let reads = Arc::clone(&ctx.disks);
    let path = mars.view.path.clone();
    let table = tokio::task::spawn_blocking(move || reads.table(&path))
        .await
        .map_err(|_| StepError::new(ErrorCode::Cancelled, untouched()))?
        .map_err(|error| {
            refused(
                ErrorCode::VerifyFailed,
                format!("reading the partition table of {}: {error}", mars.view.path),
            )
            .because(FailureReason::ScanFailed)
        })?;
    let TableKind::Gpt(gpt) = table.kind else {
        return Err(refused(
            ErrorCode::DiskChanged,
            format!("{} has no whole GPT", mars.view.path),
        )
        .because(FailureReason::TableChanged));
    };
    Ok(gpt)
}

fn planned(entry: &GptEntry, role: PartitionRole, sector: u64) -> PlannedPartition {
    PlannedPartition {
        number: entry.number,
        role,
        start_bytes: entry.first_lba.saturating_mul(sector),
        size_bytes: (entry.last_lba + 1)
            .saturating_sub(entry.first_lba)
            .saturating_mul(sector),
        type_guid: entry.type_guid.to_string(),
        name: entry.name.clone(),
        partuuid: entry.unique_guid.to_string(),
        no_auto: role == PartitionRole::Root,
    }
}

#[cfg(test)]
mod tests {
    use mars_install_proto::UnfinishedAction;

    use super::*;
    use crate::steps::failure::erased_and_unfinished;

    #[test]
    fn a_repair_failure_never_says_the_disk_was_erased() {
        let written = StepError::new(ErrorCode::ToolFailed, erased_and_unfinished());
        assert_eq!(left_untouched(written).disk_effect, DiskEffect::Untouched);
        let rebuilt = startup_files_written(StepError::new(
            ErrorCode::VerifyFailed,
            DiskEffect::Unfinished {
                next_boot_offers: vec![UnfinishedAction::InstallAgain],
            },
        ));
        assert_eq!(
            rebuilt.disk_effect,
            DiskEffect::ChangedSafely {
                changes: vec![DiskChange::StartupFilesWritten],
            }
        );
    }

    #[test]
    fn a_failure_after_the_swap_names_the_old_system_before_the_rest() {
        let set_aside = DiskChange::SystemSetAside {
            kept_as: "@old-20261210-120000".to_owned(),
        };
        let rebuilt = startup_files_written(StepError::new(ErrorCode::ToolFailed, untouched()));
        assert_eq!(
            also_changed(set_aside.clone())(rebuilt).disk_effect,
            DiskEffect::ChangedSafely {
                changes: vec![set_aside, DiskChange::StartupFilesWritten],
            }
        );
    }
}
