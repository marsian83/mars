use mars_install_proto::DiskEffect;

use super::live_steps::LiveSteps;
use super::live_steps::journal_failed;
use crate::journal::NvramRecord;
use crate::state::Confirmed;
use crate::steps;
use crate::steps::StepError;
use crate::steps::esp_windows;
use crate::steps::esp_windows::WindowsEsp;
use crate::steps::failure::erased_and_unfinished;
use crate::steps::target;

impl LiveSteps {
    pub(super) async fn undo(&self, install: &Confirmed) -> Result<DiskEffect, StepError> {
        self.log
            .line("cancelled: stopping the copy and closing the disk");
        let erased = erased_and_unfinished();
        self.copy.stop().await;
        let windows_esp_written = self.windows_esp_written().await;
        let mut held = self.session.lock().await;
        let mut effect = if install.erases_the_disk() {
            erased.clone()
        } else {
            DiskEffect::RolledBack
        };
        if let Some(session) = held
            .as_ref()
            .filter(|session| session.digest == install.plan.digest)
            && session.partitioned.is_some()
        {
            let disk = session.installed_disk(&install.plan, &erased)?;
            target::release_target(&self.ctx, &disk, &erased).await?;
            if let (Some(esp), Some(written)) = (WindowsEsp::of(&disk), &windows_esp_written) {
                esp_windows::remove_ours_from_windows_esp(&self.ctx, &esp, written).await?;
            }
            if install.plan.body.beside.is_some() {
                effect = steps::undo_beside_partitions(&self.ctx, &install.plan, &session.chosen)
                    .await?;
                let store = self.ctx.efivars.as_ref();
                if matches!(NvramRecord::read(store), Ok(Some(_))) {
                    NvramRecord::delete(store).map_err(|error| journal_failed(&error, &effect))?;
                }
            }
        }
        *held = None;
        drop(held);
        *self.journal.lock().await = None;
        *self.temporary_key.lock().await = None;
        self.log.line("the disk is closed");
        Ok(effect)
    }
}
