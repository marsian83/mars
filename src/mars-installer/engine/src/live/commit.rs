use std::time::Duration;

use mars_install_proto::Contents;
use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::SystemKind;
use tokio::time;
use tokio::time::Instant;

use super::live_steps::LiveSteps;
use super::live_steps::chosen_for;
use super::live_steps::journal_failed;
use super::live_steps::the_session;
use super::session::Session;
use super::survey::shares_windows_esp;
use crate::journal::Phase;
use crate::medium;
use crate::medium::MediumResult;
use crate::plan;
use crate::scan::Scan;
use crate::state::Confirmed;
use crate::state::ProgressSink;
use crate::steps;
use crate::steps::StepError;
use crate::steps::StepErrorCode;
use crate::steps::target::HardwareClock;

const MEDIUM_CHECK_WAIT: Duration = Duration::from_secs(30 * 60);
const MEDIUM_CHECK_POLL: Duration = Duration::from_secs(2);
const NTFS: &str = "ntfs";

impl LiveSteps {
    pub(super) async fn prepare(&self, install: &Confirmed) -> Result<(), StepError> {
        if shares_windows_esp(&install.plan) {
            return Err(untouched(
                StepErrorCode::DiskChanged,
                "installing on Windows' ESP is not offered yet",
            ));
        }
        let chosen = chosen_for(self, &install.plan)
            .ok_or_else(|| untouched(StepErrorCode::DiskChanged, "this plan was not made here"))?;
        self.medium_checked().await?;
        let ctx = &self.ctx;
        let scan = plan::scan_machine(ctx, &self.beside)
            .await
            .map_err(|error| untouched(StepErrorCode::ToolFailed, &error.to_string()))?;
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
        let held = self.session_for(install, &DiskEffect::Untouched).await?;
        let session = held
            .as_ref()
            .ok_or_else(|| untouched(StepErrorCode::DiskChanged, "no install is prepared"))?;
        let record =
            session.prepared.record.as_ref().ok_or_else(|| {
                untouched(StepErrorCode::DiskChanged, "a shrink needs the variable")
            })?;
        steps::shrink_neighbour(
            &self.ctx,
            &self.beside,
            &install.plan,
            &session.chosen,
            record,
            progress,
        )
        .await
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
            )?;
            steps::partition_beside(&self.ctx, &install.plan, &session.chosen).await?
        } else {
            steps::partition_whole_disk(
                &self.ctx,
                &install.plan,
                &session.chosen,
                &session.prepared.target,
            )
            .await?
        };
        session.partitioned = Some(partitioned);
        Ok(())
    }

    async fn medium_checked(&self) -> Result<(), StepError> {
        let given_up_at = Instant::now() + MEDIUM_CHECK_WAIT;
        loop {
            match medium::read_result(&self.paths.medium_result).await {
                Some(MediumResult::Passed { .. }) => return Ok(()),
                Some(MediumResult::Failed { fault, path }) => {
                    let about = format!(
                        "the USB stick failed its check: {fault:?} {}",
                        path.unwrap_or_default()
                    );
                    return Err(untouched(StepErrorCode::ImageDamaged, &about));
                }
                None if Instant::now() >= given_up_at => {
                    return Err(untouched(
                        StepErrorCode::ToolFailed,
                        "the USB stick's check did not finish",
                    ));
                }
                None => time::sleep(MEDIUM_CHECK_POLL).await,
            }
        }
    }
}

pub(super) fn variable_phase(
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

fn untouched(code: StepErrorCode, about: &str) -> StepError {
    StepError::new(code, DiskEffect::Untouched).about(about.to_owned())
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
            disks: vec![disk("nvme0n1", vec![]), disk("sda", vec![ntfs()])],
        };
        assert_eq!(clock_for(&kept_ntfs, &target, true), HardwareClock::Local);
    }
}
