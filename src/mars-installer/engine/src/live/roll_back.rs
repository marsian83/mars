use mars_install_proto::DiskEffect;

use super::live_steps::LiveSteps;
use super::live_steps::journal_failed;
use crate::journal::NvramRecord;
use crate::journal::Unreadable;
use crate::state::Confirmed;
use crate::steps;
use crate::steps::StepError;
use crate::steps::target;

impl LiveSteps {
    pub(super) async fn undo(&self, install: &Confirmed) -> Result<DiskEffect, StepError> {
        self.log
            .line("cancelled: stopping the copy and closing the disk");
        self.copy.halt().await;
        let mut held = self.session.lock().await;
        let mut effect = DiskEffect::Untouched;
        if let Some(session) = held
            .as_mut()
            .filter(|session| session.digest == install.plan.digest)
        {
            let before = session.prepared.ledger.effect();
            if session.partitioned.is_some() {
                let disk = session.installed_disk(&install.plan, &before)?;
                target::release_target(&self.ctx, &disk, &before).await?;
            }
            if install.plan.body.beside.is_some() {
                steps::undo_beside(
                    &self.ctx,
                    &mut session.prepared.ledger,
                    &install.plan.body.path,
                    &session.chosen,
                )
                .await?;
                let left = session.prepared.ledger.effect();
                NvramRecord::forget(
                    self.ctx.efivars.as_ref(),
                    &session.prepared.install_id,
                    Unreadable::Delete,
                )
                .map_err(|error| journal_failed(&error, &left))?;
            }
            effect = session.prepared.ledger.effect();
        }
        *held = None;
        drop(held);
        *self.journal.lock().await = None;
        *self.temporary_key.lock().await = None;
        self.log.line("the disk is closed");
        Ok(effect)
    }
}
