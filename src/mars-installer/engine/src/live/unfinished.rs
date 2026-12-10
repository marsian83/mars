use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::Plan;
use mars_install_proto::UnfinishedInstall;

use super::install_log::InstallLog;
use super::install_log::described;
use super::live_steps::LiveContext;
use super::live_steps::journal_failed;
use super::unfinished_verdict::Verdict;
use super::unfinished_verdict::judged;
use crate::journal::DiskJournal;
use crate::journal::EspWritten;
use crate::journal::JOURNAL_DIR;
use crate::journal::JournalRecord;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::journal::RootName;
use crate::journal::SLOT_NAMES;
use crate::journal::newest_valid;
use crate::plan::ChosenDisk;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::scan;
use crate::scan::ScannedDisk;
use crate::steps::StepError;
use crate::steps::StepErrorCode;
use crate::steps::tool;

const MTYPE: &str = "/usr/bin/mtype";
const LSBLK: &str = "/usr/bin/lsblk";
pub(super) const MOUNT: &str = "/usr/bin/mount";
pub(super) const UMOUNT: &str = "/usr/bin/umount";
const QUICK: Duration = Duration::from_secs(30);
const OUR_BOOT_NAMES: [&str; 2] = ["mars-efi", "mars-boot"];
const ESP_OPTIONS: &str = "umask=0077";
const FOUND_ESP: &str = "found-esp";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FoundInstall {
    pub(super) disk: DiskId,
    pub(super) disk_path: String,
    pub(super) root_number: u32,
    pub(super) esp_node: String,
    pub(super) partition_nodes: Vec<String>,
    pub(super) beside: Option<BesideRemoval>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BesideRemoval {
    pub(super) plan: Plan,
    pub(super) chosen: ChosenDisk,
    pub(super) windows_esp: Option<EspWritten>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SysPartition {
    pub(super) number: u32,
    pub(super) name: String,
    pub(super) node: String,
}

struct OnDisk {
    root: Option<(RootName, u32)>,
    esp_node: Option<String>,
    journal: Option<JournalRecord>,
    nodes: Vec<String>,
}

pub(super) struct Unfinished {
    pub(super) offered: Option<UnfinishedInstall>,
    pub(super) found: Option<FoundInstall>,
}

pub(super) async fn find(ctx: &LiveContext, log: &InstallLog) -> Unfinished {
    let mut unfinished = Unfinished {
        offered: None,
        found: None,
    };
    let scanned = match scan::scan(&ctx.runner, &ctx.devices, &ctx.system).await {
        Ok(scanned) => scanned,
        Err(error) => {
            log.line(&format!("looking for an unfinished install: {error}"));
            return unfinished;
        }
    };
    let nvram = match NvramRecord::read(ctx.efivars.as_ref()) {
        Ok(nvram) => nvram,
        Err(error) => {
            log.line(&format!("reading the install variable: {error}"));
            None
        }
    };
    let mut nvram_matched = false;
    for disk in &scanned.disks {
        let on_disk = on_disk(ctx, disk).await;
        let nvram_here = match &nvram {
            Some(record) => {
                let guid = disk_guid(ctx, disk).await;
                same_guid(&guid, &record.disk_guid).then_some(record)
            }
            None => None,
        };
        nvram_matched |= nvram_here.is_some();
        let journal_phase = on_disk.journal.as_ref().map(|record| record.phase);
        let removal = beside_removal(disk, &on_disk);
        let verdict = judged(
            on_disk.root.map(|(name, _)| name),
            journal_phase,
            nvram_here.map(|record| record.phase),
            removal.is_some(),
        );
        match verdict {
            Verdict::CleanUp => clean_up(ctx, log, &on_disk, nvram_here.is_some()).await,
            Verdict::Offer { stage, offers } if unfinished.offered.is_none() => {
                log.line(&format!(
                    "{} holds an unfinished install: {stage:?}",
                    disk.view.path
                ));
                unfinished.found = found_install(disk, &on_disk, removal);
                unfinished.offered = Some(UnfinishedInstall {
                    disk: disk.view.id.clone(),
                    model: disk.view.model.clone(),
                    stage,
                    offers,
                });
            }
            Verdict::Nothing | Verdict::Offer { .. } => {}
        }
    }
    let stale_variable = nvram
        .as_ref()
        .is_some_and(|record| matches!(record.phase, Phase::Preflight | Phase::Done));
    if !nvram_matched && stale_variable {
        forget_variable(ctx, log);
    }
    unfinished
}

fn beside_removal(disk: &ScannedDisk, on_disk: &OnDisk) -> Option<BesideRemoval> {
    let record = on_disk.journal.as_ref()?;
    record.plan.beside.as_ref()?;
    Some(BesideRemoval {
        plan: Plan {
            body: record.plan.clone(),
            digest: record.plan_digest.clone(),
        },
        chosen: ChosenDisk {
            id: disk.view.id.clone(),
            sequence: disk.view.sequence?,
        },
        windows_esp: record.windows_esp.clone(),
    })
}

fn found_install(
    disk: &ScannedDisk,
    on_disk: &OnDisk,
    beside: Option<BesideRemoval>,
) -> Option<FoundInstall> {
    Some(FoundInstall {
        disk: disk.view.id.clone(),
        disk_path: disk.view.path.clone(),
        root_number: on_disk.root?.1,
        esp_node: on_disk.esp_node.clone()?,
        partition_nodes: on_disk.nodes.clone(),
        beside,
    })
}

async fn on_disk(ctx: &LiveContext, disk: &ScannedDisk) -> OnDisk {
    let kernel_name = disk.view.path.trim_start_matches("/dev/");
    let partitions = partitions_in_sysfs(&ctx.system.sys.join("block").join(kernel_name));
    let root = partitions
        .iter()
        .find_map(|partition| Some((RootName::of(&partition.name)?, partition.number)));
    let esp_node = partitions
        .iter()
        .find(|partition| OUR_BOOT_NAMES.contains(&partition.name.as_str()))
        .map(|partition| partition.node.clone());
    let journal = match (&root, &esp_node) {
        (Some(_), Some(esp)) => read_journal(&ctx.runner, esp).await,
        _ => None,
    };
    OnDisk {
        root,
        esp_node,
        journal,
        nodes: partitions
            .into_iter()
            .map(|partition| partition.node)
            .collect(),
    }
}

pub(super) fn partitions_in_sysfs(disk_dir: &Path) -> Vec<SysPartition> {
    let Ok(entries) = fs::read_dir(disk_dir) else {
        return Vec::new();
    };
    let mut partitions: Vec<SysPartition> = entries
        .flatten()
        .filter(|entry| entry.path().join("partition").is_file())
        .filter_map(|entry| fs::read_to_string(entry.path().join("uevent")).ok())
        .filter_map(|uevent| partition_in_uevent(&uevent))
        .collect();
    partitions.sort_by_key(|partition| partition.number);
    partitions
}

pub(super) fn partition_in_uevent(uevent: &str) -> Option<SysPartition> {
    let field = |key: &str| {
        uevent
            .lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
    };
    Some(SysPartition {
        number: field("PARTN")?.parse().ok()?,
        name: field("PARTNAME").unwrap_or_default().to_owned(),
        node: format!("/dev/{}", field("DEVNAME")?),
    })
}

async fn read_journal<R: Runner>(runner: &R, esp_node: &str) -> Option<JournalRecord> {
    let mut slots = [None, None];
    for (slot, name) in slots.iter_mut().zip(SLOT_NAMES) {
        let inside = format!("::{JOURNAL_DIR}/{name}");
        let call = ToolCall::new(MTYPE, &["-i", esp_node, &inside], QUICK);
        *slot = runner
            .run(&call)
            .await
            .ok()
            .filter(|output| output.succeeded())
            .map(|output| output.stdout);
    }
    let [a, b] = &slots;
    newest_valid([a.as_deref(), b.as_deref()]).map(|(_, record)| record)
}

async fn disk_guid(ctx: &LiveContext, disk: &ScannedDisk) -> String {
    let call = ToolCall::new(
        LSBLK,
        &[
            "--nodeps",
            "--noheadings",
            "--output",
            "PTUUID",
            &disk.view.path,
        ],
        QUICK,
    );
    match ctx.runner.run(&call).await {
        Ok(output) if output.succeeded() => {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }
        _ => String::new(),
    }
}

fn same_guid(seen: &str, recorded: &str) -> bool {
    !seen.is_empty() && seen.eq_ignore_ascii_case(recorded)
}

async fn clean_up(ctx: &LiveContext, log: &InstallLog, on_disk: &OnDisk, variable_is_ours: bool) {
    if let (Some(esp), Some(_)) = (&on_disk.esp_node, &on_disk.journal) {
        match remove_journal(ctx, esp).await {
            Ok(()) => log.line(&format!("removed a finished install's journal from {esp}")),
            Err(error) => log.line(&format!(
                "removing the finished install's journal from {esp}: {}",
                described(&error)
            )),
        }
    }
    if variable_is_ours {
        forget_variable(ctx, log);
    }
}

fn forget_variable(ctx: &LiveContext, log: &InstallLog) {
    match NvramRecord::delete(ctx.efivars.as_ref()) {
        Ok(()) => log.line("deleted a stale install variable"),
        Err(error) => log.line(&format!("deleting the stale install variable: {error}")),
    }
}

async fn remove_journal(ctx: &LiveContext, esp_node: &str) -> Result<(), StepError> {
    let effect = DiskEffect::Untouched;
    let mount_point = mount_esp(ctx, esp_node, &effect).await?;
    let removed = match DiskJournal::open(&mount_point).await {
        Ok(Some(journal)) => journal.remove().await,
        Ok(None) => Ok(()),
        Err(error) => Err(error),
    };
    unmount(ctx, &mount_point, &effect).await?;
    removed.map_err(|error| journal_failed(&error, &effect))
}

pub(super) async fn mount_esp(
    ctx: &LiveContext,
    esp_node: &str,
    effect: &DiskEffect,
) -> Result<PathBuf, StepError> {
    let mount_point = ctx.work_dir.join(FOUND_ESP);
    tokio::fs::create_dir_all(&mount_point)
        .await
        .map_err(|error| {
            StepError::new(StepErrorCode::ToolFailed, effect.clone())
                .about(format!("making {}: {error}", mount_point.display()))
        })?;
    let at = mount_point.display().to_string();
    let mount = ToolCall::write(
        MOUNT,
        &["--types", "vfat", "--options", ESP_OPTIONS, esp_node, &at],
        QUICK,
    );
    tool::succeeded(&ctx.runner, &mount, effect).await?;
    Ok(mount_point)
}

pub(super) async fn unmount(
    ctx: &LiveContext,
    mount_point: &Path,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let at = mount_point.display().to_string();
    let call = ToolCall::write(UMOUNT, &[&at], QUICK);
    tool::succeeded(&ctx.runner, &call, effect)
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partition_is_read_from_its_uevent() {
        let uevent = "MAJOR=259\nMINOR=2\nDEVNAME=nvme0n1p2\nDEVTYPE=partition\nDISKSEQ=9\nPARTN=2\nPARTNAME=mars-installing\n";
        assert_eq!(
            partition_in_uevent(uevent),
            Some(SysPartition {
                number: 2,
                name: "mars-installing".to_owned(),
                node: "/dev/nvme0n1p2".to_owned(),
            })
        );
        let unnamed = "DEVNAME=sda1\nDEVTYPE=partition\nPARTN=1\n";
        assert_eq!(
            partition_in_uevent(unnamed).map(|part| part.name),
            Some(String::new())
        );
        assert_eq!(partition_in_uevent("DEVNAME=sda\nDEVTYPE=disk\n"), None);
    }

    #[test]
    fn partitions_are_found_under_their_disk_in_sysfs() {
        let sys = tempfile::tempdir().unwrap();
        let disk = sys.path().join("nvme0n1");
        for (name, partn, label) in [
            ("nvme0n1p2", 2, "mars-installing"),
            ("nvme0n1p1", 1, "mars-efi"),
        ] {
            let dir = disk.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("partition"), format!("{partn}\n")).unwrap();
            fs::write(
                dir.join("uevent"),
                format!("DEVNAME={name}\nPARTN={partn}\nPARTNAME={label}\n"),
            )
            .unwrap();
        }
        fs::create_dir_all(disk.join("queue")).unwrap();
        let found = partitions_in_sysfs(&disk);
        assert_eq!(
            found
                .iter()
                .map(|part| part.name.as_str())
                .collect::<Vec<_>>(),
            ["mars-efi", "mars-installing"]
        );
    }

    #[test]
    fn guids_match_regardless_of_case_but_never_when_unread() {
        assert!(same_guid("8a1f-ABCD", "8A1F-abcd"));
        assert!(!same_guid("", ""));
    }
}
