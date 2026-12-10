use std::path::Path;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedInstall;

use super::install_log::described;
use super::live_steps::LiveSteps;
use super::live_steps::journal_failed;
use super::unfinished;
use super::unfinished::BesideRemoval;
use super::unfinished::FoundInstall;
use super::work_mount;
use super::write_access;
use crate::journal::DiskJournal;
use crate::journal::JournalError;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::journal::RootName;
use crate::steps;
use crate::steps::FirmwareEntry;
use crate::steps::StepError;
use crate::steps::esp_windows;
use crate::steps::esp_windows::WindowsEsp;
use crate::steps::failure::complete_but_not_started;
use crate::steps::firmware_entry;
use crate::steps::target::layout;
use crate::steps::tool;

impl LiveSteps {
    pub(super) async fn resolve(
        &self,
        offered: &UnfinishedInstall,
        action: UnfinishedAction,
    ) -> Result<DiskEffect, StepError> {
        match action {
            UnfinishedAction::InstallAgain | UnfinishedAction::Leave => Ok(DiskEffect::Untouched),
            UnfinishedAction::Remove => {
                self.log
                    .line("removing the unfinished install found at start");
                self.remove_found(offered).await
            }
            UnfinishedAction::Finish => {
                self.log.line("finishing the install found at start");
                let result = self.finish_found(offered).await;
                if let Err(error) = &result {
                    self.log
                        .line(&format!("finishing failed: {}", described(error)));
                }
                result
            }
        }
    }

    async fn found_and_writable(
        &self,
        offered: &UnfinishedInstall,
        effect: &DiskEffect,
    ) -> Result<FoundInstall, StepError> {
        let found = self
            .found
            .lock()
            .await
            .clone()
            .filter(|found| found.disk == offered.disk)
            .ok_or_else(|| {
                StepError::new(ErrorCode::DiskChanged, effect.clone())
                    .because(FailureReason::UnfinishedNotFound)
            })?;
        let mut writable = vec![found.disk_path.as_str()];
        writable.extend(found.partition_nodes.iter().map(String::as_str));
        write_access::made_writable(&self.ctx, &writable, effect).await?;
        Ok(found)
    }

    async fn remove_found(&self, offered: &UnfinishedInstall) -> Result<DiskEffect, StepError> {
        let effect = DiskEffect::Unfinished {
            next_boot_offers: offered.offers.clone(),
        };
        let found = self.found_and_writable(offered, &effect).await?;
        let removal = found.beside.as_ref().ok_or_else(|| {
            StepError::new(ErrorCode::DiskChanged, effect.clone())
                .because(FailureReason::UnfinishedNotBeside)
        })?;
        let removed = match removal {
            BesideRemoval::Journal {
                plan,
                chosen,
                windows_esp,
            } => {
                if let (Some(esp), Some(written)) = (WindowsEsp::of_plan(&plan.body), windows_esp) {
                    esp_windows::remove_ours_from_windows_esp(&self.ctx, &esp, written).await?;
                }
                steps::undo_beside_partitions(&self.ctx, plan, chosen).await?
            }
            BesideRemoval::Record { record, chosen } => {
                steps::undo_recorded_partitions(&self.ctx, record, &found.disk_path, chosen)
                    .await?
            }
        };
        self.forget_variable(&removed)?;
        *self.found.lock().await = None;
        Ok(removed)
    }

    async fn finish_found(&self, offered: &UnfinishedInstall) -> Result<DiskEffect, StepError> {
        let effect = complete_but_not_started();
        let found = self.found_and_writable(offered, &effect).await?;
        let mount_point = unfinished::mount_esp(&self.ctx, &found.esp_node, &effect).await?;
        let finished = self.finish_on(&found, &mount_point, &effect).await;
        let unmounted = work_mount::unmount_if_mounted(&self.ctx, &mount_point, &effect).await;
        finished?;
        unmounted?;
        *self.found.lock().await = None;
        Ok(DiskEffect::ChangedSafely {
            changes: Vec::new(),
        })
    }

    async fn finish_on(
        &self,
        found: &FoundInstall,
        esp_mount: &Path,
        effect: &DiskEffect,
    ) -> Result<(), StepError> {
        let mut journal = DiskJournal::open(esp_mount)
            .await
            .map_err(|error| journal_failed(&error, effect))?
            .ok_or_else(|| not_complete("its journal is gone", effect))?;
        let record = journal.record().clone();
        if !matches!(
            record.phase,
            Phase::Checked | Phase::EntryWriting | Phase::EntryWritten
        ) {
            return Err(not_complete("its checks never passed", effect));
        }
        let esp_partuuid = layout::firmware_esp_partuuid(&record.plan)
            .ok_or_else(|| not_complete("its plan names no ESP", effect))?;
        let entry = if record.plan.beside.is_some() {
            firmware_entry::add_firmware_entry_on_shared_esp(&self.ctx, &mut journal, &esp_partuuid)
                .await?
        } else {
            firmware_entry::add_firmware_entry(&self.ctx, &mut journal, &esp_partuuid).await?
        };
        match entry {
            FirmwareEntry::Added(_) | FirmwareEntry::Reused(_) => {}
            FirmwareEntry::RemovablePathOnly { refused } => self.log.line(&format!(
                "the firmware took no entry, so the removable path starts Mars: {}",
                described(&refused)
            )),
        }
        let rename = RootName::Finished.relabel(&found.disk_path, found.root_number);
        tool::succeeded(&self.ctx.runner, &rename, effect).await?;
        journal
            .set_phase(Phase::Done)
            .await
            .map_err(|error| journal_failed(&error, effect))?;
        self.forget_variable(effect)?;
        journal
            .remove()
            .await
            .map_err(|error| journal_failed(&error, effect))
    }

    fn forget_variable(&self, effect: &DiskEffect) -> Result<(), StepError> {
        let store = self.ctx.efivars.as_ref();
        match NvramRecord::read(store) {
            Ok(None) => Ok(()),
            Ok(Some(_)) | Err(JournalError::NvramUnreadable(_)) => {
                NvramRecord::delete(store).map_err(|error| journal_failed(&error, effect))
            }
            Err(error) => Err(journal_failed(&error, effect)),
        }
    }
}

fn not_complete(why: &str, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::VerifyFailed, effect.clone())
        .because(FailureReason::UnfinishedNotFinishable)
        .with_line(why)
}
