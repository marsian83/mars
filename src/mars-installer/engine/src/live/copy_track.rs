use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::Secret;

use super::commit::variable_phase;
use super::live_steps::LiveSteps;
use super::live_steps::journal_failed;
use super::live_steps::the_session;
use super::session::OpenedRoot;
use super::session::out_of_order;
use crate::calibration;
use crate::journal::Phase;
use crate::journal::StepName;
use crate::runner::LockedBytes;
use crate::state::Confirmed;
use crate::state::ProgressSink;
use crate::steps;
use crate::steps::Argon2Cost;
use crate::steps::FormatInputs;
use crate::steps::StepError;
use crate::steps::failure::erased_and_unfinished;
use crate::steps::write_image;
use crate::steps::write_image::WriteInputs;

impl LiveSteps {
    pub(super) async fn format_root(&self, install: &Confirmed) -> Result<(), StepError> {
        let erased = erased_and_unfinished();
        self.copy.stop().await;
        let mut held = self.session_for(install, &erased).await?;
        let session = the_session(&mut held, &erased)?;
        variable_phase(self, session, Phase::Formatting, &erased).await?;
        let opened = steps::format_and_open(
            &self.ctx,
            &FormatInputs {
                plan: &install.plan,
                partitioned: session.partitioned(&erased)?,
                install_id: &session.prepared.install_id,
                firmware: &session.prepared.firmware,
                iso_build: &self.iso_build,
            },
        )
        .await?;
        session.opened = Some(OpenedRoot {
            root_device: opened.root_device,
            esp_mount: opened.esp_mount,
        });
        session.written = None;
        session.installed = None;
        *self.journal.lock().await = Some(opened.journal);
        *self.temporary_key.lock().await = opened.temporary_key;
        Ok(())
    }

    pub(super) async fn write_root(
        &self,
        install: &Confirmed,
        progress: ProgressSink<'_>,
    ) -> Result<(), StepError> {
        let erased = erased_and_unfinished();
        let root_device = {
            let mut held = self.session_for(install, &erased).await?;
            the_session(&mut held, &erased)?
                .opened(&erased)?
                .root_device
                .clone()
        };
        self.phase_reached(install, Phase::Writing, &erased).await?;
        let inputs = WriteInputs {
            image: &self.paths.root_image,
            device: &root_device,
            copy: &self.copy,
        };
        let written = write_image::write_image(&self.ctx, &inputs, progress).await?;
        self.log.line(&format!(
            "the image's filesystem {} is now {}; scrub: {}",
            written.image_fsid, written.fsid, written.scrub_summary
        ));
        self.journal_finished(StepName::WriteImage, &erased).await?;
        let mut held = self.session_for(install, &erased).await?;
        the_session(&mut held, &erased)?.written = Some(written);
        Ok(())
    }

    async fn calibrated_cost(&self) -> Option<Argon2Cost> {
        match calibration::calibrated_cost(&self.paths.luks_result).await {
            Ok(cost) => cost,
            Err(error) => {
                self.log
                    .line(&format!("keys use the standard cost: {error}"));
                None
            }
        }
    }

    pub(super) async fn enrol(
        &self,
        install: &Confirmed,
        passphrase: &Secret,
    ) -> Result<Secret, StepError> {
        let erased = erased_and_unfinished();
        let device = self.luks_device(install, &erased).await?;
        let passphrase = locked(passphrase, &erased)?;
        let cost = self.calibrated_cost().await;
        let recovery = {
            let mut key = self.temporary_key.lock().await;
            steps::enrol_keys(&self.ctx, &device, &mut key, &passphrase, cost).await?
        };
        self.journal_finished(StepName::Keys, &erased).await?;
        Ok(recovery.into_wire())
    }

    pub(super) async fn replace_key(
        &self,
        install: &Confirmed,
        old: &Secret,
        new: &Secret,
    ) -> Result<(), StepError> {
        let erased = erased_and_unfinished();
        let device = self.luks_device(install, &erased).await?;
        let (old, new) = (locked(old, &erased)?, locked(new, &erased)?);
        let cost = self.calibrated_cost().await;
        steps::change_passphrase(&self.ctx, &device, &old, &new, cost).await
    }

    pub(super) async fn phase_reached(
        &self,
        install: &Confirmed,
        phase: Phase,
        effect: &DiskEffect,
    ) -> Result<(), StepError> {
        {
            let mut held = self.session_for(install, effect).await?;
            variable_phase(self, the_session(&mut held, effect)?, phase, effect).await?;
        }
        self.journal_phase(phase, effect).await
    }

    async fn journal_phase(&self, phase: Phase, effect: &DiskEffect) -> Result<(), StepError> {
        let mut journal = self.journal.lock().await;
        let journal = journal
            .as_mut()
            .ok_or_else(|| out_of_order("the install journal is not open", effect))?;
        journal
            .set_phase(phase)
            .await
            .map_err(|error| journal_failed(&error, effect))
    }

    pub(super) async fn journal_finished(
        &self,
        step: StepName,
        effect: &DiskEffect,
    ) -> Result<(), StepError> {
        self.journal_finished_at(step, None, effect).await
    }

    pub(super) async fn journal_finished_at(
        &self,
        step: StepName,
        phase: Option<Phase>,
        effect: &DiskEffect,
    ) -> Result<(), StepError> {
        let mut journal = self.journal.lock().await;
        let journal = journal
            .as_mut()
            .ok_or_else(|| out_of_order("the install journal is not open", effect))?;
        let phase = phase.unwrap_or(journal.record().phase);
        journal
            .finish(step, phase)
            .await
            .map_err(|error| journal_failed(&error, effect))
    }

    async fn luks_device(
        &self,
        install: &Confirmed,
        effect: &DiskEffect,
    ) -> Result<String, StepError> {
        if !install.encrypts() {
            return Err(out_of_order("this install has no encrypted volume", effect));
        }
        let mut held = self.session_for(install, effect).await?;
        let session = the_session(&mut held, effect)?;
        Ok(session.partitioned(effect)?.root.node.clone())
    }
}

fn locked(secret: &Secret, effect: &DiskEffect) -> Result<LockedBytes, StepError> {
    LockedBytes::copy_of(secret.expose().as_bytes()).map_err(|error| {
        StepError::new(ErrorCode::ToolFailed, effect.clone())
            .because(FailureReason::MemoryNotLocked)
            .with_line(error.to_string())
    })
}
