use std::sync::Arc;
use std::time::Duration;

use mars_install_proto::Disk;
use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::FoundMars;
use mars_install_proto::PartitionRole;
use mars_install_proto::PlanBody;
use mars_install_proto::PlannedPartition;

use super::live_steps::LiveContext;
use super::unfinished::SysPartition;
use super::unfinished::partitions_in_sysfs;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::scan;
use crate::steps::StepError;
use crate::steps::StepErrorCode;
use crate::steps::target::Encryption;
use crate::steps::target::EspPlace;
use crate::steps::target::InstalledDisk;
use crate::table::GptEntry;
use crate::table::TableKind;

const CRYPTSETUP: &str = "/usr/bin/cryptsetup";
const QUICK: Duration = Duration::from_secs(30);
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

pub(super) fn refused(code: StepErrorCode, what: String) -> StepError {
    StepError::new(code, untouched()).about(what)
}

pub(super) async fn all_mars(ctx: &LiveContext) -> Result<Vec<MarsDisk>, StepError> {
    let scanned = scan::scan(&ctx.runner, &ctx.devices, &ctx.system)
        .await
        .map_err(|error| {
            refused(
                StepErrorCode::ToolFailed,
                format!("looking at the disks: {error}"),
            )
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
            refused(
                StepErrorCode::DiskChanged,
                "the disk with Mars on it is gone".to_owned(),
            )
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
    let reads = Arc::clone(&ctx.disks);
    let path = mars.view.path.clone();
    let table = tokio::task::spawn_blocking(move || reads.table(&path))
        .await
        .map_err(|_| StepError::new(StepErrorCode::Cancelled, untouched()))?
        .map_err(|error| {
            refused(
                StepErrorCode::VerifyFailed,
                format!("reading the partition table of {}: {error}", mars.view.path),
            )
        })?;
    let TableKind::Gpt(gpt) = table.kind else {
        return Err(refused(
            StepErrorCode::DiskChanged,
            format!("{} has no whole GPT", mars.view.path),
        ));
    };
    let sector = mars.view.logical_sector_bytes;
    let entry = |number: u32, role| {
        gpt.entries
            .iter()
            .find(|entry| entry.number == number)
            .map(|entry| planned(entry, role, sector))
            .ok_or_else(|| {
                refused(
                    StepErrorCode::DiskChanged,
                    format!("partition {number} is not in the table"),
                )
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
