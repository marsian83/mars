use std::collections::BTreeMap;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering;
use std::time::Duration;

use mars_install_proto::Disk;
use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::ErrorCode;
use mars_install_proto::LogTarget;
use mars_install_proto::Machine;
use mars_install_proto::Plan;
use mars_install_proto::Progress;
use mars_install_proto::Refusal;
use mars_install_proto::Secret;
use mars_install_proto::Step;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedInstall;
use tokio::time;

use super::file::FailFile;
use super::file::TimingFile;
use super::plans;
use super::repair::RepairFile;
use crate::answers::FinalAnswers;
use crate::answers::TypableSet;
use crate::live;
use crate::medium::MediumFault;
use crate::state::Confirmed;
use crate::state::InstallSteps;
use crate::state::PlanRefusal;
use crate::state::PlanRequest;
use crate::state::PowerAction;
use crate::state::ProgressSink;
use crate::state::ShrinkBounds;
use crate::state::ShrinkTarget;
use crate::steps::StepError;
use crate::steps::StepErrorCode;
use crate::steps::ToolFailure;
use crate::steps::failure::erased_and_unfinished;

const CHECK_UNITS: u64 = 100;
const PERCENT: u64 = 100;

pub struct FixtureSteps {
    pub(super) machine: Machine,
    pub(super) timing: Timing,
    pub(super) fail: Option<PlannedFailure>,
    pub(super) medium_fault: Option<MediumFault>,
    pub(super) recovery_key: String,
    pub(super) typable_beyond_ascii: BTreeMap<String, String>,
    pub(super) repair: RepairFile,
}

pub(super) struct Timing {
    tick: Duration,
    scan: Duration,
    plan: Duration,
    step: Duration,
    copy: Duration,
    copy_bytes: u64,
    shrink: Duration,
    check_shrink: Duration,
}

impl From<&TimingFile> for Timing {
    fn from(file: &TimingFile) -> Self {
        Self {
            tick: Duration::from_millis(file.tick_ms.max(1)),
            scan: Duration::from_millis(file.scan_ms),
            plan: Duration::from_millis(file.plan_ms),
            step: Duration::from_millis(file.step_ms),
            copy: Duration::from_secs(file.copy_seconds),
            copy_bytes: file.copy_bytes,
            shrink: Duration::from_secs(file.shrink_seconds),
            check_shrink: Duration::from_secs(file.check_shrink_seconds),
        }
    }
}

pub(super) struct PlannedFailure {
    step: Step,
    at_percent: Option<u64>,
    code: StepErrorCode,
    disk_effect: DiskEffect,
    tool: Option<ToolFailure>,
    times_left: AtomicU32,
}

impl From<FailFile> for PlannedFailure {
    fn from(file: FailFile) -> Self {
        Self {
            step: file.step,
            at_percent: file.at_percent,
            code: step_code(file.code),
            disk_effect: file.disk_effect,
            tool: file.tool.map(|tool| ToolFailure {
                call: tool.call,
                exit_code: tool.exit_code,
                stderr_tail: tool.stderr_tail,
            }),
            times_left: AtomicU32::new(file.times),
        }
    }
}

impl Timing {
    pub(super) fn tick(&self) -> Duration {
        self.tick
    }

    pub(super) fn scan(&self) -> Duration {
        self.scan
    }

    pub(super) fn step(&self) -> Duration {
        self.step
    }
}

impl PlannedFailure {
    fn strikes(&self, step: Step, percent: Option<u64>) -> bool {
        let reached = match (self.at_percent, percent) {
            (None, _) => true,
            (Some(at), Some(now)) => now >= at,
            (Some(_), None) => false,
        };
        step == self.step
            && reached
            && self
                .times_left
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                    left.checked_sub(1)
                })
                .is_ok()
    }
}

impl FixtureSteps {
    async fn simulate(&self, step: Step, install: &Confirmed) -> Result<(), StepError> {
        time::sleep(self.timing.step).await;
        self.failure_at(step, None, install)
    }

    async fn simulate_progress(
        &self,
        step: Step,
        install: &Confirmed,
        length: Duration,
        total: u64,
        progress: ProgressSink<'_>,
    ) -> Result<(), StepError> {
        let ticks = ticks_in(length, self.timing.tick);
        for tick in 1..=ticks {
            time::sleep(self.timing.tick).await;
            let done = share(total, tick, ticks);
            self.failure_at(step, Some(share(PERCENT, tick, ticks)), install)?;
            progress(Progress { done, total });
        }
        Ok(())
    }

    fn failure_at(
        &self,
        step: Step,
        percent: Option<u64>,
        install: &Confirmed,
    ) -> Result<(), StepError> {
        let Some(fail) = self
            .fail
            .as_ref()
            .filter(|fail| fail.strikes(step, percent))
        else {
            return Ok(());
        };
        let error = StepError {
            code: fail.code,
            disk_effect: fail.disk_effect.clone(),
            tool: fail.tool.clone(),
        };
        Err(live::exact_account(step, error, &install.plan.body, None))
    }

    fn disk(&self, target: &ShrinkTarget) -> Result<&Disk, PlanRefusal> {
        self.machine
            .disks
            .iter()
            .find(|disk| disk.id == target.disk && disk.sequence == Some(target.sequence))
            .ok_or(PlanRefusal::DiskGone)
    }
}

fn ticks_in(length: Duration, tick: Duration) -> u64 {
    let ticks = length.as_millis() / tick.as_millis().max(1);
    u64::try_from(ticks).unwrap_or(u64::MAX).max(1)
}

fn share(total: u64, tick: u64, ticks: u64) -> u64 {
    let exact = u128::from(total) * u128::from(tick) / u128::from(ticks);
    u64::try_from(exact).unwrap_or(total)
}

fn step_code(code: ErrorCode) -> StepErrorCode {
    match code {
        ErrorCode::DiskChanged => StepErrorCode::DiskChanged,
        ErrorCode::ToolFailed => StepErrorCode::ToolFailed,
        ErrorCode::VerifyFailed => StepErrorCode::VerifyFailed,
        ErrorCode::NotEnoughSpace => StepErrorCode::NotEnoughSpace,
        ErrorCode::ImageDamaged => StepErrorCode::ImageDamaged,
        ErrorCode::FirmwareRefused => StepErrorCode::FirmwareRefused,
        ErrorCode::PowerLost => StepErrorCode::PowerLost,
        ErrorCode::Cancelled => StepErrorCode::Cancelled,
        ErrorCode::AnswerRefused => StepErrorCode::AnswerRefused,
    }
}

impl InstallSteps for FixtureSteps {
    async fn scan(&self) -> Result<Machine, StepError> {
        time::sleep(self.timing.scan).await;
        Ok(self.machine.clone())
    }

    async fn plan(&self, request: &PlanRequest) -> Result<Plan, PlanRefusal> {
        time::sleep(self.timing.plan).await;
        plans::plan_for(&self.machine, request)
    }

    async fn check_shrink(
        &self,
        target: &ShrinkTarget,
        progress: ProgressSink<'_>,
    ) -> Result<ShrinkBounds, Refusal> {
        let bounds = self
            .disk(target)
            .and_then(|disk| plans::shrink_bounds(disk, target.partition));
        let bounds = match bounds {
            Ok(bounds) => bounds,
            Err(PlanRefusal::Refused(why)) => return Err(why),
            Err(_) => return Err(Refusal::ShrinkNotChecked),
        };
        let ticks = ticks_in(self.timing.check_shrink, self.timing.tick);
        for tick in 1..=ticks {
            time::sleep(self.timing.tick).await;
            progress(Progress {
                done: share(CHECK_UNITS, tick, ticks),
                total: CHECK_UNITS,
            });
        }
        Ok(bounds)
    }

    async fn typable_characters(&self, keymap: &str) -> Option<TypableSet> {
        let beyond = self
            .typable_beyond_ascii
            .get(keymap)
            .map_or("", String::as_str);
        Some(TypableSet::printable_ascii().with(beyond))
    }

    async fn preflight(&self, install: &Confirmed) -> Result<(), StepError> {
        self.simulate(Step::Preflight, install).await
    }

    async fn shrink(
        &self,
        install: &Confirmed,
        progress: ProgressSink<'_>,
    ) -> Result<(), StepError> {
        let length = self.timing.shrink;
        self.simulate_progress(Step::Shrink, install, length, PERCENT, progress)
            .await
    }

    async fn partition(&self, install: &Confirmed) -> Result<(), StepError> {
        self.simulate(Step::Partition, install).await
    }

    async fn format(&self, install: &Confirmed) -> Result<(), StepError> {
        self.simulate(Step::Format, install).await
    }

    async fn write_image(
        &self,
        install: &Confirmed,
        progress: ProgressSink<'_>,
    ) -> Result<(), StepError> {
        let (length, total) = (self.timing.copy, self.timing.copy_bytes);
        self.simulate_progress(Step::WriteImage, install, length, total, progress)
            .await
    }

    async fn enrol_keys(
        &self,
        install: &Confirmed,
        _passphrase: &Secret,
    ) -> Result<Secret, StepError> {
        self.simulate(Step::Keys, install).await?;
        Ok(Secret::new(self.recovery_key.clone()))
    }

    async fn replace_passphrase(
        &self,
        install: &Confirmed,
        _old: &Secret,
        _new: &Secret,
    ) -> Result<(), StepError> {
        self.simulate(Step::Keys, install).await
    }

    async fn apply_answers(
        &self,
        install: &Confirmed,
        _answers: &FinalAnswers,
    ) -> Result<(), StepError> {
        self.simulate(Step::ApplyAnswers, install).await
    }

    async fn machine_packages(&self, install: &Confirmed) -> Result<(), StepError> {
        self.simulate(Step::MachinePackages, install).await
    }

    async fn boot_setup(&self, install: &Confirmed) -> Result<(), StepError> {
        self.simulate(Step::BootSetup, install).await
    }

    async fn checks(&self, install: &Confirmed) -> Result<(), StepError> {
        self.simulate(Step::Checks, install).await
    }

    async fn firmware_entry(&self, install: &Confirmed) -> Result<(), StepError> {
        self.simulate(Step::FirmwareEntry, install).await
    }

    async fn finalize(&self, install: &Confirmed) -> Result<(), StepError> {
        self.simulate(Step::Finalize, install).await
    }

    async fn roll_back(&self, install: &Confirmed) -> Result<DiskEffect, StepError> {
        time::sleep(self.timing.step).await;
        Ok(if install.erases_the_disk() {
            erased_and_unfinished()
        } else {
            DiskEffect::RolledBack
        })
    }

    async fn resolve_unfinished(
        &self,
        _found: &UnfinishedInstall,
        action: UnfinishedAction,
    ) -> Result<DiskEffect, StepError> {
        time::sleep(self.timing.step).await;
        Ok(match action {
            UnfinishedAction::Remove => DiskEffect::RolledBack,
            UnfinishedAction::Finish => DiskEffect::ChangedSafely {
                changes: Vec::new(),
            },
            UnfinishedAction::InstallAgain | UnfinishedAction::Leave => DiskEffect::Untouched,
        })
    }

    async fn medium_check(&self) -> Result<(), StepError> {
        time::sleep(self.timing.scan).await;
        match self.medium_fault {
            None => Ok(()),
            Some(fault) => Err(
                StepError::new(StepErrorCode::ImageDamaged, DiskEffect::Untouched)
                    .about(format!("the USB stick failed its check: {fault:?}")),
            ),
        }
    }

    async fn log_targets(&self, in_use: &[DiskId]) -> Result<Vec<LogTarget>, StepError> {
        Ok(live::log_targets(&self.machine, in_use, |_| true))
    }

    async fn save_log(&self, to: &str, in_use: &[DiskId]) -> Result<(), StepError> {
        time::sleep(self.timing.tick).await;
        let offered = live::log_targets(&self.machine, in_use, |_| true);
        if offered.iter().any(|target| target.device == to) {
            Ok(())
        } else {
            Err(
                StepError::new(StepErrorCode::ToolFailed, DiskEffect::Untouched).about(format!(
                    "saving the log: {to} is not a stick the log can go on"
                )),
            )
        }
    }

    async fn try_mars(&self) -> Result<(), StepError> {
        Ok(())
    }

    async fn power(&self, _action: PowerAction) -> Result<(), StepError> {
        Ok(())
    }
}
