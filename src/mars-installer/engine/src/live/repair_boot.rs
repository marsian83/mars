use std::path::Path;
use std::time::Duration;

use super::check_failure::check_failed;
use super::install_log::described;
use super::live_steps::LiveSteps;
use super::live_steps::journal_failed;
use super::repair_disk::refused;
use super::repair_disk::startup_files_written;
use super::repair_disk::untouched;
use super::repair_mounts::Writable;
use super::tools::BOOTCTL;
use super::tools::MARS_UNDO;
use super::tools::QUICK;
use super::write_access;
use crate::journal::DiskJournal;
use crate::journal::EspWritten;
use crate::journal::InstallId;
use crate::journal::JOURNAL_FORMAT;
use crate::journal::JournalRecord;
use crate::journal::Phase;
use crate::steps::FirmwareEntry;
use crate::steps::Scope;
use crate::steps::StepError;
use crate::steps::boot_setup;
use crate::steps::boot_setup::BootSetup;
use crate::steps::checks;
use crate::steps::checks::Expected;
use crate::steps::esp_windows;
use crate::steps::esp_windows::EspFiles;
use crate::steps::esp_windows::WindowsEsp;
use crate::steps::firmware_entry;
use crate::steps::target;
use crate::steps::target::EspPlace;
use crate::steps::target::InstallRun;
use crate::steps::target::boot_files;
use crate::steps::target::layout;
use crate::steps::target::layout::ESP_MOUNT_POINT;
use crate::steps::target::loader_entry;
use crate::steps::target::loader_entry::MarsEntry;
use crate::steps::tool;
use crate::steps::write_image::noting_cleanup;
use mars_install_proto::ErrorCode;

const UNDO_TIMEOUT: Duration = Duration::from_mins(10);
const REPAIR_JOURNAL: &str = "repair-journal";
const VCONSOLE: &str = "/etc/vconsole.conf";
const FSTAB: &str = "/etc/fstab";

impl LiveSteps {
    pub(super) async fn boot_and_check(&self, writable: &Writable) -> Result<(), StepError> {
        let target = &writable.target;
        let windows_esp = WindowsEsp::of(&writable.disk);
        let setup = BootSetup {
            disk: &writable.disk,
            swap: None,
            scope: Scope::Repair,
        };
        boot_setup::set_up_boot(&self.ctx, target, &setup)
            .await
            .map_err(startup_files_written)?;
        let on_windows_esp = match &windows_esp {
            Some(esp) => Some(
                self.loader_back(writable, esp)
                    .await
                    .map_err(startup_files_written)?,
            ),
            None => None,
        };
        let vconsole_conf = tokio::fs::read_to_string(target.host_path(VCONSOLE))
            .await
            .unwrap_or_default();
        let expected = Expected {
            console_keymap: target::console_keymap(&vconsole_conf),
            vconsole_conf: !vconsole_conf.is_empty(),
            packages: &[],
            swap: None,
            windows_esp: on_windows_esp.as_ref(),
            scope: Scope::Repair,
        };
        let run = InstallRun {
            folder: InstallRun::LIVE.to_owned(),
        };
        checks::check_install(&self.ctx, target, &run, &writable.disk, &expected)
            .await
            .map_err(|failed| startup_files_written(check_failed(failed)))?;
        self.firmware_entry(writable)
            .await
            .map_err(startup_files_written)
    }

    async fn loader_back(
        &self,
        writable: &Writable,
        esp: &WindowsEsp,
    ) -> Result<EspWritten, StepError> {
        let target = &writable.target;
        let loader = boot_setup::signed_loader(target).await?;
        let files = EspFiles {
            loader: &loader,
            loader_conf: boot_files::loader_conf(&writable.disk.esp),
        };
        target::unmount_esp(&self.ctx, target).await?;
        let device = writable.disk.esp_device();
        let put = write_access::while_writable(
            &self.ctx,
            &self.log,
            &[&device],
            &untouched(),
            async || esp_windows::put_loader_back_on_windows_esp(&self.ctx, esp, &files).await,
        )
        .await;
        let mounted = target::mount_esp(&self.ctx, target, &writable.disk).await;
        match put {
            Ok(written) => mounted.map(|()| written),
            Err(error) => Err(noting_cleanup(error, mounted)),
        }
    }

    async fn firmware_entry(&self, writable: &Writable) -> Result<(), StepError> {
        let folder = self.ctx.work_dir.join(REPAIR_JOURNAL);
        let record = JournalRecord {
            format: JOURNAL_FORMAT,
            install_id: InstallId::random(),
            iso_build: self.iso_build.clone(),
            plan: writable.plan.clone(),
            plan_digest: String::new(),
            firmware: None,
            phase: Phase::Checked,
            finished: Vec::new(),
            windows_esp: None,
        };
        let mut journal = DiskJournal::create(&folder, record)
            .await
            .map_err(|error| journal_failed(&error, &untouched()))?;
        let esp_partuuid = writable.disk.esp_partuuid();
        let entry = match writable.disk.esp {
            EspPlace::Ours => {
                firmware_entry::add_firmware_entry(&self.ctx, &mut journal, esp_partuuid).await
            }
            EspPlace::Windows { .. } => {
                firmware_entry::add_firmware_entry_on_shared_esp(
                    &self.ctx,
                    &mut journal,
                    esp_partuuid,
                )
                .await
            }
        };
        if let Err(error) = journal.remove().await {
            self.log
                .line(&format!("removing the repair journal: {error}"));
        }
        match entry? {
            FirmwareEntry::Added(number) => {
                self.log.line(&format!("firmware entry {number:?} added"));
            }
            FirmwareEntry::Reused(number) => {
                self.log.line(&format!("firmware entry {number:?} reused"));
            }
            FirmwareEntry::RemovablePathOnly { refused: why } => {
                self.log.line(&format!(
                    "the firmware took no entry, so the removable path starts Mars: {}",
                    described(&why)
                ));
            }
        }
        Ok(())
    }

    pub(super) async fn arm_undo(
        &self,
        writable: &Writable,
        snapshot: u32,
    ) -> Result<(), StepError> {
        let target = &writable.target;
        let entries = target.host_path(&boot_files::entries_folder(&writable.disk.esp));
        let names = entry_names(Path::new(&entries)).await;
        let undo_entry = format!("mars-undo-{snapshot}.conf");
        let on_trial = names.iter().any(|name| {
            loader_entry::mars_entry(name) == Some(MarsEntry::Main)
                && loader_entry::entry_id(name) != *name
        });
        let call = if on_trial {
            if !names
                .iter()
                .any(|name| loader_entry::entry_id(name) == undo_entry)
            {
                return Err(refused(
                    ErrorCode::ToolFailed,
                    format!(
                        "an update is still on trial, so only its own undo entry can start; \
                         there is no {undo_entry}"
                    ),
                ));
            }
            let esp = format!("--esp-path={ESP_MOUNT_POINT}");
            target.chrooted_write(BOOTCTL, &[&esp, "set-oneshot", &undo_entry], QUICK)
        } else {
            let number = snapshot.to_string();
            target.chrooted_write(MARS_UNDO, &["undo-to", &number], UNDO_TIMEOUT)
        };
        tool::succeeded(&self.ctx.runner, &call, &untouched()).await?;
        self.log
            .line(&format!("armed the undo to point {snapshot}"));
        Ok(())
    }
}

pub(super) async fn mounts_the_found_partitions(writable: &Writable) -> Result<(), StepError> {
    if writable.disk.esp == EspPlace::Ours {
        return Ok(());
    }
    let fstab = tokio::fs::read_to_string(writable.target.host_path(FSTAB))
        .await
        .unwrap_or_default();
    layout::fstab_mounts_the_boot_partitions(&fstab, &writable.disk).map_err(|why| {
        refused(
            ErrorCode::DiskChanged,
            format!("this Mars doesn't mount the partitions found on its disk: {why}"),
        )
    })
}

async fn entry_names(folder: &Path) -> Vec<String> {
    let Ok(mut entries) = tokio::fs::read_dir(folder).await else {
        return Vec::new();
    };
    let mut names = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names
}
