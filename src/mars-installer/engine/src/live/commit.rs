use mars_install_proto::Contents;
use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::Step;
use mars_install_proto::SystemKind;

use super::live_steps::LiveSteps;
use super::live_steps::chosen_for;
use super::live_steps::journal_failed;
use super::live_steps::the_session;
use super::session::Session;
use crate::journal::NvramRecord;
use crate::journal::Phase;
use crate::journal::Unreadable;
use crate::medium;
use crate::medium::MediumResult;
use crate::plan;
use crate::result_file::ResultFileError;
use crate::scan::Scan;
use crate::state::Confirmed;
use crate::state::ProgressSink;
use crate::steps;
use crate::steps::Prepared;
use crate::steps::StepError;
use crate::steps::target::HardwareClock;
use crate::steps::write_image::noting_cleanup;

const NTFS: &str = "ntfs";

impl LiveSteps {
    pub(super) async fn prepare(&self, install: &Confirmed) -> Result<(), StepError> {
        let chosen = chosen_for(self, &install.plan)
            .ok_or_else(|| untouched(ErrorCode::DiskChanged).because(FailureReason::NotThisPlan))?;
        self.medium_checked().await?;
        let ctx = &self.ctx;
        let scan = plan::scan_machine(ctx, &self.beside)
            .await
            .map_err(|error| {
                untouched(ErrorCode::ToolFailed)
                    .because(FailureReason::ScanFailed)
                    .with_line(error.to_string())
            })?;
        let clock = clock_for(&scan, &chosen.id, install.erases_the_disk());
        let prepared = if install.plan.body.beside.is_some() {
            steps::preflight_beside(ctx, &self.beside, &install.plan, &chosen).await?
        } else {
            steps::preflight(ctx, &install.plan, &chosen).await?
        };
        *self.journal.lock().await = None;
        *self.temporary_key.lock().await = None;
        *self.session.lock().await = Some(Session {
            digest: install.plan.digest.clone(),
            chosen,
            clock,
            prepared,
            partitioned: None,
            opened: None,
            written: None,
            installed: None,
            released: None,
        });
        Ok(())
    }

    pub(super) async fn shrink_neighbour(
        &self,
        install: &Confirmed,
        progress: ProgressSink<'_>,
    ) -> Result<(), StepError> {
        let mut held = self.session_for(install, &DiskEffect::Untouched).await?;
        let session = the_session(&mut held, &DiskEffect::Untouched)?;
        let Prepared { record, ledger, .. } = &mut session.prepared;
        let record = record.as_ref().ok_or_else(|| {
            untouched(ErrorCode::DiskChanged).with_line("a shrink needs the variable")
        })?;
        let shrunk = steps::shrink_neighbour(
            &self.ctx,
            &self.beside,
            &install.plan,
            &session.chosen,
            record,
            ledger,
            progress,
        )
        .await;
        self.forgotten_if_nothing_left(&mut session.prepared, Step::Shrink, shrunk)
    }

    pub(super) async fn partition_disk(&self, install: &Confirmed) -> Result<(), StepError> {
        let mut held = self.session_for(install, &DiskEffect::Untouched).await?;
        let session = the_session(&mut held, &DiskEffect::Untouched)?;
        let partitioned = if install.plan.body.beside.is_some() {
            variable_phase(
                self,
                session,
                Phase::PartitionsPlanned,
                &DiskEffect::Untouched,
            )
            .await?;
            let partitioned = steps::partition_beside(
                &self.ctx,
                &install.plan,
                &session.chosen,
                &mut session.prepared.ledger,
            )
            .await;
            self.forgotten_if_nothing_left(&mut session.prepared, Step::Partition, partitioned)?
        } else {
            steps::partition_whole_disk(
                &self.ctx,
                &install.plan,
                &session.chosen,
                &session.prepared.target,
                &mut session.prepared.ledger,
            )
            .await?
        };
        session.partitioned = Some(partitioned);
        Ok(())
    }

    fn forgotten_if_nothing_left<T>(
        &self,
        prepared: &mut Prepared,
        step: Step,
        result: Result<T, StepError>,
    ) -> Result<T, StepError> {
        let Err(error) = result else {
            return result;
        };
        if !prepared.ledger.leaves_nothing(step, &error) {
            return Err(error);
        }
        let Some(record) = prepared.record.take() else {
            return Err(error);
        };
        let forgotten = NvramRecord::forget(
            self.ctx.efivars.as_ref(),
            &record.install_id,
            Unreadable::Keep,
        )
        .map_err(|failed| journal_failed(&failed, &error.disk_effect));
        if forgotten.is_err() {
            prepared.record = Some(record);
        }
        Err(noting_cleanup(error, forgotten))
    }

    pub(super) async fn medium_check_now(&self) -> Result<(), StepError> {
        let result = medium::result_when_written(&self.paths.medium_result).await;
        medium_passed(result.map(Some))
    }

    async fn medium_checked(&self) -> Result<(), StepError> {
        medium_passed(medium::read_result(&self.paths.medium_result).await)
    }
}

fn medium_passed(result: Result<Option<MediumResult>, ResultFileError>) -> Result<(), StepError> {
    match result {
        Ok(Some(MediumResult::Passed { .. })) => Ok(()),
        Ok(Some(MediumResult::Failed { fault, path })) => Err(untouched(ErrorCode::ImageDamaged)
            .with_line(format!(
                "the USB stick failed its check: {fault:?} {}",
                path.unwrap_or_default()
            ))),
        Ok(None) => {
            Err(untouched(ErrorCode::ToolFailed)
                .with_line("the USB stick's check has not finished"))
        }
        Err(error) => Err(untouched(ErrorCode::ToolFailed).with_line(error.to_string())),
    }
}

pub(super) async fn variable_phase(
    live: &LiveSteps,
    session: &mut Session,
    phase: Phase,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let Some(record) = session.prepared.record.as_mut() else {
        return Ok(());
    };
    record.phase = phase;
    record
        .write(live.ctx.efivars.as_ref())
        .await
        .map_err(|error| journal_failed(&error, effect))
}

pub(super) fn clock_for(scan: &Scan, target: &DiskId, erases_target: bool) -> HardwareClock {
    let windows_kept = scan
        .disks
        .iter()
        .filter(|disk| !erases_target || disk.view.id != *target)
        .flat_map(|disk| &disk.view.partitions)
        .any(|partition| {
            let named_windows = partition
                .system
                .as_ref()
                .is_some_and(|system| system.kind == SystemKind::Windows);
            let windows_contents = match &partition.contents {
                Contents::BitLocker => true,
                Contents::Filesystem { fs, .. } => fs == NTFS,
                _ => false,
            };
            named_windows || windows_contents
        });
    if windows_kept {
        HardwareClock::Local
    } else {
        HardwareClock::Utc
    }
}

fn untouched(code: ErrorCode) -> StepError {
    StepError::new(code, DiskEffect::Untouched)
}

#[cfg(test)]
mod tests {
    use mars_install_proto::Availability;
    use mars_install_proto::Disk;
    use mars_install_proto::Firmware;
    use mars_install_proto::Partition;
    use mars_install_proto::Transport;

    use super::*;
    use crate::scan::DeviceNumber;
    use crate::scan::ScannedDisk;

    fn disk(name: &str, contents: Vec<Contents>) -> ScannedDisk {
        ScannedDisk {
            view: Disk {
                id: DiskId(name.to_owned()),
                path: format!("/dev/{name}"),
                model: "Bob's disk".to_owned(),
                size_bytes: 1 << 40,
                logical_sector_bytes: 512,
                physical_sector_bytes: 4096,
                sequence: Some(1),
                transport: Transport::Nvme,
                removable: false,
                signature: None,
                partitions: contents
                    .into_iter()
                    .enumerate()
                    .map(|(index, contents)| Partition {
                        path: format!("/dev/{name}p{index}"),
                        number: u32::try_from(index).ok(),
                        start_bytes: 0,
                        size_bytes: 1 << 30,
                        contents,
                        system: None,
                    })
                    .collect(),
                whole: Availability::Available,
                beside: Vec::new(),
            },
            device_number: DeviceNumber {
                major: 259,
                minor: 0,
            },
        }
    }

    fn ntfs() -> Contents {
        Contents::Filesystem {
            fs: NTFS.to_owned(),
            label: None,
        }
    }

    #[test]
    fn the_clock_is_local_only_while_windows_stays_on_another_disk() {
        let target = DiskId("nvme0n1".to_owned());
        let erased_windows = Scan {
            firmware: Firmware::Uefi,
            secure_boot: false,
            disks: vec![disk("nvme0n1", vec![ntfs()]), disk("sda", vec![])],
        };
        assert_eq!(
            clock_for(&erased_windows, &target, true),
            HardwareClock::Utc
        );
        assert_eq!(
            clock_for(&erased_windows, &target, false),
            HardwareClock::Local
        );
        let kept_windows = Scan {
            firmware: Firmware::Uefi,
            secure_boot: false,
            disks: vec![
                disk("nvme0n1", vec![]),
                disk("sda", vec![Contents::BitLocker]),
            ],
        };
        assert_eq!(
            clock_for(&kept_windows, &target, true),
            HardwareClock::Local
        );
        let kept_ntfs = Scan {
            firmware: Firmware::Uefi,
            secure_boot: false,
            disks: vec![disk("nvme0n1", vec![]), disk("sda", vec![ntfs()])],
        };
        assert_eq!(clock_for(&kept_ntfs, &target, true), HardwareClock::Local);
    }
}
