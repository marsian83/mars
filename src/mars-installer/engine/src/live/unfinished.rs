use std::fs;
use std::path::Path;
use std::path::PathBuf;

use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedInstall;
use mars_install_proto::UnfinishedStage;

use super::install_log::InstallLog;
use super::install_log::described;
use super::live_steps::LiveContext;
use super::live_steps::journal_failed;
use super::tools::LSBLK;
use super::tools::MTYPE;
use super::tools::QUICK;
use super::unfinished_verdict::Verdict;
use super::unfinished_verdict::judged;
use super::work_mount;
use super::work_mount::Mounting;
use crate::journal::DiskJournal;
use crate::journal::InstallId;
use crate::journal::InstallMode;
use crate::journal::JOURNAL_DIR;
use crate::journal::JournalError;
use crate::journal::JournalRecord;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::journal::RootName;
use crate::journal::SLOT_NAMES;
use crate::journal::Unreadable;
use crate::journal::newest_valid;
use crate::plan::ChosenDisk;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::runner::ToolOutput;
use crate::scan;
use crate::scan::ScannedDisk;
use crate::steps::StepError;
use crate::steps::nodes;
use crate::table::same_guid_text;

const OUR_BOOT_NAMES: [&str; 2] = ["mars-efi", "mars-boot"];
const ESP_OPTIONS: &str = "umask=0077";
const FOUND_ESP: &str = "found-esp";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FoundInstall {
    pub(super) disk: DiskId,
    pub(super) disk_path: String,
    pub(super) root_number: Option<u32>,
    pub(super) esp_node: Option<String>,
    pub(super) partition_nodes: Vec<String>,
    pub(super) beside: Option<BesideRemoval>,
    pub(super) record_id: Option<InstallId>,
}

impl FoundInstall {
    pub(super) fn devices(&self) -> Vec<&str> {
        [self.disk_path.as_str()]
            .into_iter()
            .chain(self.partition_nodes.iter().map(String::as_str))
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum BesideRemoval {
    Journal {
        record: Box<JournalRecord>,
        chosen: ChosenDisk,
    },
    Record {
        record: Box<NvramRecord>,
        chosen: ChosenDisk,
    },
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
    let (nvram, unreadable) = match read_nvram(ctx, log) {
        NvramSeen::Record(record) => (Some(*record), false),
        NvramSeen::Unreadable => (None, true),
        NvramSeen::Nothing => (None, false),
    };
    let mut nvram_matched = false;
    for disk in &scanned.disks {
        let on_disk = on_disk(ctx, disk).await;
        let nvram_here = record_of_disk(ctx, disk, nvram.as_ref()).await;
        nvram_matched |= nvram_here.is_some();
        let journal_phase = on_disk.journal.as_ref().map(|record| record.phase);
        let removal = beside_removal(ctx, disk, &on_disk, nvram_here);
        let verdict = judged(
            on_disk.root.map(|(name, _)| name),
            journal_phase,
            nvram_here.map(|record| record.phase),
            removal.is_some(),
        );
        match verdict {
            Verdict::CleanUp => clean_up(ctx, log, &on_disk, nvram_here).await,
            Verdict::Offer { stage, offers } if unfinished.offered.is_none() => {
                log.line(&format!(
                    "{} holds an unfinished install: {stage:?}",
                    disk.view.path
                ));
                unfinished.found = Some(found_install(disk, &on_disk, removal, nvram_here));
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
    if !nvram_matched && let Some(record) = &nvram {
        forget_if_stale(ctx, log, record);
    }
    if unreadable && unfinished.offered.is_none() {
        log.line("the install variable can't be read");
        unfinished.offered = Some(unreadable_record_offer());
    }
    unfinished
}

async fn record_of_disk<'record>(
    ctx: &LiveContext,
    disk: &ScannedDisk,
    nvram: Option<&'record NvramRecord>,
) -> Option<&'record NvramRecord> {
    let record = nvram?;
    let guid = disk_guid(ctx, disk).await;
    same_guid(&guid, &record.disk_guid).then_some(record)
}

fn forget_if_stale(ctx: &LiveContext, log: &InstallLog, record: &NvramRecord) {
    if matches!(record.phase, Phase::Preflight | Phase::Done) {
        forget_variable(ctx, log, record);
    }
}

fn unreadable_record_offer() -> UnfinishedInstall {
    UnfinishedInstall {
        disk: DiskId(String::new()),
        model: String::new(),
        stage: UnfinishedStage::UnreadableRecord,
        offers: vec![UnfinishedAction::Forget, UnfinishedAction::Leave],
    }
}

enum NvramSeen {
    Nothing,
    Record(Box<NvramRecord>),
    Unreadable,
}

fn read_nvram(ctx: &LiveContext, log: &InstallLog) -> NvramSeen {
    match NvramRecord::read(ctx.efivars.as_ref()) {
        Ok(Some(record)) => NvramSeen::Record(Box::new(record)),
        Ok(None) => NvramSeen::Nothing,
        Err(JournalError::NvramUnreadable(why)) => {
            log.line(&format!("the install variable is unreadable: {why}"));
            NvramSeen::Unreadable
        }
        Err(error) => {
            log.line(&format!("reading the install variable: {error}"));
            NvramSeen::Nothing
        }
    }
}

fn beside_removal(
    ctx: &LiveContext,
    disk: &ScannedDisk,
    on_disk: &OnDisk,
    nvram: Option<&NvramRecord>,
) -> Option<BesideRemoval> {
    let chosen = ChosenDisk {
        id: disk.view.id.clone(),
        sequence: disk.view.sequence?,
    };
    match (&on_disk.journal, nvram) {
        (Some(journal), _) => {
            journal.plan.beside.as_ref()?;
            Some(BesideRemoval::Journal {
                record: Box::new(journal.clone()),
                chosen,
            })
        }
        (None, Some(record)) if removable_by_record(ctx, disk, record) => {
            Some(BesideRemoval::Record {
                record: Box::new(record.clone()),
                chosen,
            })
        }
        (None, _) => None,
    }
}

fn removable_by_record(ctx: &LiveContext, disk: &ScannedDisk, record: &NvramRecord) -> bool {
    let kernel_name = disk.view.path.trim_start_matches("/dev/");
    let ours_on_disk = record.partitions.iter().any(|partition| {
        nodes::partition_by_partuuid(&ctx.system, &partition.partuuid)
            .is_ok_and(|node| node.disk_kernel_name == kernel_name)
    });
    record.mode == InstallMode::Beside && record.phase >= Phase::PartitionsPlanned && ours_on_disk
}

fn found_install(
    disk: &ScannedDisk,
    on_disk: &OnDisk,
    beside: Option<BesideRemoval>,
    nvram: Option<&NvramRecord>,
) -> FoundInstall {
    FoundInstall {
        disk: disk.view.id.clone(),
        disk_path: disk.view.path.clone(),
        root_number: on_disk.root.map(|(_, number)| number),
        esp_node: on_disk.esp_node.clone(),
        partition_nodes: on_disk.nodes.clone(),
        beside,
        record_id: nvram.map(|record| record.install_id.clone()),
    }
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
            .filter(ToolOutput::succeeded)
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
    !seen.is_empty() && same_guid_text(seen, recorded)
}

async fn clean_up(
    ctx: &LiveContext,
    log: &InstallLog,
    on_disk: &OnDisk,
    variable: Option<&NvramRecord>,
) {
    if let (Some(esp), Some(_)) = (&on_disk.esp_node, &on_disk.journal) {
        match remove_journal(ctx, esp).await {
            Ok(()) => log.line(&format!("removed a finished install's journal from {esp}")),
            Err(error) => log.line(&format!(
                "removing the finished install's journal from {esp}: {}",
                described(&error)
            )),
        }
    }
    if let Some(record) = variable {
        forget_variable(ctx, log, record);
    }
}

fn forget_variable(ctx: &LiveContext, log: &InstallLog, record: &NvramRecord) {
    match NvramRecord::forget(ctx.efivars.as_ref(), &record.install_id, Unreadable::Keep) {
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
    work_mount::unmount_if_mounted(ctx, &mount_point, &effect).await?;
    removed.map_err(|error| journal_failed(&error, &effect))
}

pub(super) async fn mount_esp(
    ctx: &LiveContext,
    esp_node: &str,
    effect: &DiskEffect,
) -> Result<PathBuf, StepError> {
    let esp = Mounting {
        device: esp_node,
        fs: "vfat",
        options: ESP_OPTIONS,
    };
    work_mount::mount_in_work(ctx, FOUND_ESP, esp, effect).await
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
