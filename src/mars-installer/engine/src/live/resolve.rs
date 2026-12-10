use std::path::Path;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedInstall;
use mars_install_proto::UnfinishedStage;

use super::install_log::described;
use super::live_steps::LiveSteps;
use super::live_steps::journal_failed;
use super::unfinished;
use super::unfinished::BesideRemoval;
use super::unfinished::FoundInstall;
use super::work_mount;
use super::write_access;
use crate::journal::DiskJournal;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::journal::RootName;
use crate::journal::Unreadable;
use crate::steps;
use crate::steps::DiskLedger;
use crate::steps::FirmwareEntry;
use crate::steps::StepError;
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
            UnfinishedAction::InstallAgain | UnfinishedAction::Leave => {
                self.forget_shrink_record(offered).await
            }
            UnfinishedAction::Forget => {
                self.log.line("forgetting the unreadable install variable");
                NvramRecord::forget_unreadable(self.ctx.efivars.as_ref())
                    .map_err(|error| journal_failed(&error, &DiskEffect::Untouched))?;
                Ok(DiskEffect::Untouched)
            }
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

    async fn forget_shrink_record(
        &self,
        offered: &UnfinishedInstall,
    ) -> Result<DiskEffect, StepError> {
        let shrink_only = matches!(
            offered.stage,
            UnfinishedStage::ShrunkOnly | UnfinishedStage::ShrinkInterrupted
        );
        if !shrink_only {
            return Ok(DiskEffect::Untouched);
        }
        let effect = DiskEffect::Unfinished {
            next_boot_offers: offered.offers.clone(),
        };
        let found = self.found_for(offered, &effect).await?;
        if let Some(install_id) = &found.record_id {
            self.log.line("forgetting the shrink's install variable");
            NvramRecord::forget(self.ctx.efivars.as_ref(), install_id, Unreadable::Keep)
                .map_err(|error| journal_failed(&error, &effect))?;
        }
        *self.found.lock().await = None;
        Ok(DiskEffect::Untouched)
    }

    async fn found_for(
        &self,
        offered: &UnfinishedInstall,
        effect: &DiskEffect,
    ) -> Result<FoundInstall, StepError> {
        self.found
            .lock()
            .await
            .clone()
            .filter(|found| found.disk == offered.disk)
            .ok_or_else(|| {
                StepError::new(ErrorCode::DiskChanged, effect.clone())
                    .because(FailureReason::UnfinishedNotFound)
            })
    }

    async fn remove_found(&self, offered: &UnfinishedInstall) -> Result<DiskEffect, StepError> {
        let effect = DiskEffect::Unfinished {
            next_boot_offers: offered.offers.clone(),
        };
        let found = self.found_for(offered, &effect).await?;
        let removal = found.beside.as_ref().ok_or_else(|| {
            StepError::new(ErrorCode::DiskChanged, effect.clone())
                .because(FailureReason::UnfinishedNotBeside)
        })?;
        let devices = found.devices();
        let removed =
            write_access::while_writable(&self.ctx, &self.log, &devices, &effect, async || {
                self.remove_on(&found, removal).await
            })
            .await?;
        *self.found.lock().await = None;
        Ok(removed)
    }

    async fn remove_on(
        &self,
        found: &FoundInstall,
        removal: &BesideRemoval,
    ) -> Result<DiskEffect, StepError> {
        let (mut ledger, chosen, install_id) = match removal {
            BesideRemoval::Journal { record, chosen } => {
                (DiskLedger::of_journal(record), chosen, &record.install_id)
            }
            BesideRemoval::Record { record, chosen } => {
                (DiskLedger::of_record(record), chosen, &record.install_id)
            }
        };
        let removed = steps::undo_beside(&self.ctx, &mut ledger, &found.disk_path, chosen).await?;
        NvramRecord::forget(self.ctx.efivars.as_ref(), install_id, Unreadable::Keep)
            .map_err(|error| journal_failed(&error, &removed))?;
        Ok(removed)
    }

    async fn finish_found(&self, offered: &UnfinishedInstall) -> Result<DiskEffect, StepError> {
        let effect = complete_but_not_started();
        let found = self.found_for(offered, &effect).await?;
        let esp_node = found
            .esp_node
            .as_deref()
            .ok_or_else(|| not_complete("its boot partition is gone", &effect))?;
        let devices = found.devices();
        write_access::while_writable(&self.ctx, &self.log, &devices, &effect, async || {
            let mount_point = unfinished::mount_esp(&self.ctx, esp_node, &effect).await?;
            let finished = self.finish_on(&found, &mount_point, &effect).await;
            let unmounted = work_mount::unmount_if_mounted(&self.ctx, &mount_point, &effect).await;
            finished?;
            unmounted
        })
        .await?;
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
        let root_number = found
            .root_number
            .ok_or_else(|| not_complete("its root partition is gone", effect))?;
        let rename = RootName::Finished.relabel(&found.disk_path, root_number);
        tool::succeeded(&self.ctx.runner, &rename, effect).await?;
        journal
            .set_phase(Phase::Done)
            .await
            .map_err(|error| journal_failed(&error, effect))?;
        NvramRecord::forget(
            self.ctx.efivars.as_ref(),
            &record.install_id,
            Unreadable::Keep,
        )
        .map_err(|error| journal_failed(&error, effect))?;
        journal
            .remove()
            .await
            .map_err(|error| journal_failed(&error, effect))
    }
}

fn not_complete(why: &str, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::VerifyFailed, effect.clone())
        .because(FailureReason::UnfinishedNotFinishable)
        .with_line(why)
}
