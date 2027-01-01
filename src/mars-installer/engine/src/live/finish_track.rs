use mars_install_proto::Check;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;

use super::check_failure::check_failed;
use super::commit::variable_phase;
use super::install_answers::install_answers;
use super::install_log::described;
use super::live_steps::LiveSteps;
use super::live_steps::journal_failed;
use super::live_steps::the_session;
use super::session::Installed;
use super::session::Session;
use super::session::out_of_order;
use super::wifi;
use crate::answers::FinalAnswers;
use crate::hardware;
use crate::journal::DiskJournal;
use crate::journal::EspWritten;
use crate::journal::Phase;
use crate::journal::StepName;
use crate::state::Confirmed;
use crate::steps::DiskWork;
use crate::steps::FirmwareEntry;
use crate::steps::Scope;
use crate::steps::StepError;
use crate::steps::apply;
use crate::steps::boot_setup;
use crate::steps::boot_setup::BootSetup;
use crate::steps::checks;
use crate::steps::checks::Expected;
use crate::steps::esp_windows;
use crate::steps::esp_windows::EspBooks;
use crate::steps::esp_windows::EspFiles;
use crate::steps::esp_windows::WindowsEsp;
use crate::steps::failure::complete_but_not_started;
use crate::steps::failure::erased_and_unfinished;
use crate::steps::finalize;
use crate::steps::firmware_entry;
use crate::steps::machine_packages;
use crate::steps::machine_packages::OfflineStore;
use crate::steps::target;
use crate::steps::target::InstallRun;
use crate::steps::target::boot_files;
use crate::steps::write_image;
use crate::steps::write_image::SCRUB_FOUND_NOTHING;

impl LiveSteps {
    pub(super) async fn apply(
        &self,
        install: &Confirmed,
        answers: &FinalAnswers,
    ) -> Result<(), StepError> {
        let erased = erased_and_unfinished();
        self.phase_reached(install, Phase::Applying, &erased)
            .await?;
        let mut held = self.session_for(install, &erased).await?;
        let session = the_session(&mut held, &erased)?;
        let disk = session.installed_disk(&install.plan, &erased)?;
        let target = target::mount_target(&self.ctx, &disk).await?;
        let wifi_profile = wifi::chosen_profile(answers, &erased).await?;
        let chosen = install_answers(answers, session.clock, wifi_profile);
        let applied =
            apply::apply_answers(&self.ctx, &target, &disk, &chosen, &answers.user.password)
                .await?;
        session.installed = Some(Installed {
            target,
            swap: applied.swap,
            console_keymap: chosen.keyboard.console_keymap,
            packages: Vec::new(),
        });
        Ok(())
    }

    pub(super) async fn packages(&self, install: &Confirmed) -> Result<(), StepError> {
        let erased = erased_and_unfinished();
        let needs = hardware::read_result(&self.paths.hardware_result)
            .await
            .map_err(|error| {
                StepError::new(ErrorCode::ToolFailed, erased.clone())
                    .because(FailureReason::HardwareListMissing)
                    .with_line(error.to_string())
            })?
            .ok_or_else(|| {
                StepError::new(ErrorCode::ToolFailed, erased.clone())
                    .because(FailureReason::HardwareListMissing)
            })?;
        if !needs.missing.is_empty() {
            self.log.line(&format!(
                "the USB stick lacks these machine packages: {}",
                needs.missing.join(" ")
            ));
        }
        let mut held = self.session_for(install, &erased).await?;
        let session = the_session(&mut held, &erased)?;
        let installed = session
            .installed
            .as_mut()
            .ok_or_else(|| out_of_order("the answers are not applied yet", &erased))?;
        machine_packages::install_machine_packages(
            &self.ctx,
            &installed.target,
            &live_run(),
            &OfflineStore::on_the_medium(),
            &needs.install,
        )
        .await?;
        installed.packages = needs.install;
        Ok(())
    }

    pub(super) async fn boot(&self, install: &Confirmed) -> Result<(), StepError> {
        let erased = erased_and_unfinished();
        self.phase_reached(install, Phase::Boot, &erased).await?;
        let mut held = self.session_for(install, &erased).await?;
        let session = the_session(&mut held, &erased)?;
        let disk = session.installed_disk(&install.plan, &erased)?;
        let installed = session
            .installed
            .as_ref()
            .ok_or_else(|| out_of_order("the answers are not applied yet", &erased))?;
        let setup = BootSetup {
            disk: &disk,
            swap: installed.swap,
            scope: Scope::Fresh,
        };
        boot_setup::set_up_boot(&self.ctx, &installed.target, &setup).await?;
        let Some(windows_esp) = WindowsEsp::of(&disk) else {
            return Ok(());
        };
        let loader = boot_setup::signed_loader(&installed.target).await?;
        let files = EspFiles {
            loader: &loader,
            loader_conf: boot_files::loader_conf(&disk.esp),
        };
        target::unmount_esp(&self.ctx, &installed.target).await?;
        let put = {
            let mut journal = self.journal.lock().await;
            let journal = journal
                .as_mut()
                .ok_or_else(|| out_of_order("the install journal is not open", &erased))?;
            let books = EspBooks {
                journal,
                record: session.prepared.record.as_mut(),
                ledger: &mut session.prepared.ledger,
            };
            esp_windows::put_loader_on_windows_esp(&self.ctx, &windows_esp, &files, books).await
        };
        target::mount_esp(&self.ctx, &installed.target, &disk).await?;
        let written = put?;
        self.log.line(&format!(
            "added {} to Windows' ESP {}",
            written
                .files
                .iter()
                .map(|file| file.path.as_str())
                .collect::<Vec<_>>()
                .join(" and "),
            written.partuuid
        ));
        Ok(())
    }

    pub(super) async fn check(&self, install: &Confirmed) -> Result<(), StepError> {
        let erased = erased_and_unfinished();
        let windows_esp = self.windows_esp_written().await;
        {
            let mut held = self.session_for(install, &erased).await?;
            let session = the_session(&mut held, &erased)?;
            self.image_still_written(session, &erased).await?;
            let disk = session.installed_disk(&install.plan, &erased)?;
            let installed = session.installed(&erased)?;
            let expected = Expected {
                console_keymap: &installed.console_keymap,
                vconsole_conf: true,
                packages: &installed.packages,
                swap: installed.swap,
                windows_esp: windows_esp.as_ref(),
                scope: Scope::Fresh,
            };
            checks::check_install(&self.ctx, &installed.target, &live_run(), &disk, &expected)
                .await
                .map_err(check_failed)?;
            variable_phase(self, session, Phase::Checked, &erased).await?;
        }
        self.journal_finished_at(StepName::Checks, Some(Phase::Checked), &erased)
            .await
    }

    pub(super) async fn entry(&self, install: &Confirmed) -> Result<(), StepError> {
        let erased = erased_and_unfinished();
        let esp_partuuid = {
            let mut held = self.session_for(install, &erased).await?;
            let session = the_session(&mut held, &erased)?;
            variable_phase(self, session, Phase::EntryWriting, &erased).await?;
            session
                .installed_disk(&install.plan, &erased)?
                .esp_partuuid()
                .to_owned()
        };
        let entry = {
            let mut journal = self.journal.lock().await;
            let journal = journal
                .as_mut()
                .ok_or_else(|| out_of_order("the install journal is not open", &erased))?;
            if install.plan.body.beside.is_some() {
                firmware_entry::add_firmware_entry_on_shared_esp(&self.ctx, journal, &esp_partuuid)
                    .await?
            } else {
                firmware_entry::add_firmware_entry(&self.ctx, journal, &esp_partuuid).await?
            }
        };
        {
            let mut held = self.session_for(install, &erased).await?;
            let session = the_session(&mut held, &erased)?;
            if let FirmwareEntry::Added(number) = &entry {
                session.prepared.ledger.record(DiskWork::FirmwareEntry {
                    number: Some(*number),
                    esp_partuuid,
                });
                if let Some(record) = session.prepared.record.as_mut() {
                    record.entry = Some(number.0);
                }
            }
            let phase = match &entry {
                FirmwareEntry::Added(_) | FirmwareEntry::Reused(_) => Phase::EntryWritten,
                FirmwareEntry::RemovablePathOnly { .. } => Phase::Checked,
            };
            variable_phase(self, session, phase, &erased).await?;
        }
        match entry {
            FirmwareEntry::Added(number) => {
                self.log.line(&format!("firmware entry {number:?} added"));
            }
            FirmwareEntry::Reused(number) => {
                self.log.line(&format!("firmware entry {number:?} reused"));
            }
            FirmwareEntry::RemovablePathOnly { refused } => self.log.line(&format!(
                "the firmware took no entry, so the removable path starts Mars: {}",
                described(&refused)
            )),
        }
        Ok(())
    }

    pub(super) async fn finish(&self, install: &Confirmed) -> Result<(), StepError> {
        let effect = complete_but_not_started();
        let mut held = self.session_for(install, &effect).await?;
        let session = the_session(&mut held, &effect)?;
        let disk = session.installed_disk(&install.plan, &effect)?;
        let journal = self.journal_for_finalize(session, &effect).await?;
        let released = match journal {
            Some(journal) => {
                let installed = session.installed(&effect)?;
                finalize::finalize(
                    &self.ctx,
                    &installed.target,
                    &disk,
                    self.log.path(),
                    journal,
                )
                .await?
            }
            None => target::release_target(&self.ctx, &disk, &effect).await?,
        };
        session.released = Some(released);
        session.prepared.let_shutdown_through();
        Ok(())
    }

    pub(super) async fn windows_esp_written(&self) -> Option<EspWritten> {
        self.journal
            .lock()
            .await
            .as_ref()
            .and_then(|journal| journal.record().windows_esp.clone())
    }

    async fn journal_for_finalize(
        &self,
        session: &Session,
        effect: &DiskEffect,
    ) -> Result<Option<DiskJournal>, StepError> {
        if let Some(journal) = self.journal.lock().await.take() {
            return Ok(Some(journal));
        }
        let esp_mount = &session.opened(effect)?.esp_mount;
        DiskJournal::open(esp_mount)
            .await
            .map_err(|error| journal_failed(&error, effect))
    }

    async fn image_still_written(
        &self,
        session: &Session,
        effect: &DiskEffect,
    ) -> Result<(), StepError> {
        let written = session
            .written
            .as_ref()
            .ok_or_else(|| out_of_order("the image is not written yet", effect))?;
        if written.scrub_summary != SCRUB_FOUND_NOTHING {
            return Err(image_check_failed(&format!(
                "the scrub after the copy found: {}",
                written.scrub_summary
            )));
        }
        let device = &session.opened(effect)?.root_device;
        let fsid = write_image::read_fsid(&self.ctx.runner, device, effect).await?;
        if fsid == written.fsid && fsid != written.image_fsid {
            Ok(())
        } else {
            Err(image_check_failed(&format!(
                "the root's filesystem id is {fsid}, not the fresh {}",
                written.fsid
            )))
        }
    }
}

fn live_run() -> InstallRun {
    InstallRun {
        folder: InstallRun::LIVE.to_owned(),
    }
}

fn image_check_failed(why: &str) -> StepError {
    StepError::new(ErrorCode::VerifyFailed, erased_and_unfinished())
        .of_check(Check::Image)
        .with_line(why)
}
