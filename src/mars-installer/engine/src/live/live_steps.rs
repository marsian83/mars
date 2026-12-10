use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::sync::PoisonError;

use mars_efi::Efivarfs;
use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::LogTarget;
use mars_install_proto::Machine;
use mars_install_proto::Plan;
use mars_install_proto::PlanBody;
use mars_install_proto::Refusal;
use mars_install_proto::Secret;
use mars_install_proto::Step;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedInstall;
use tokio::sync::Mutex;
use tokio::sync::MutexGuard;

use super::install_log::InstallLog;
use super::live_paths::LivePaths;
use super::session::PlansSeen;
use super::session::Session;
use super::unfinished::FoundInstall;
use crate::answers::FinalAnswers;
use crate::answers::TypableSet;
use crate::devices::RealDevices;
use crate::journal::DiskJournal;
use crate::journal::EspWritten;
use crate::journal::JournalError;
use crate::plan;
use crate::plan::BesideState;
use crate::plan::ChosenDisk;
use crate::runner::RealRunner;
use crate::scan::SystemView;
use crate::state::Confirmed;
use crate::state::InstallSteps;
use crate::state::PlanRefusal;
use crate::state::PlanRequest;
use crate::state::PowerAction;
use crate::state::ProgressSink;
use crate::state::ShrinkBounds;
use crate::state::ShrinkTarget;
use crate::steps::Logind;
use crate::steps::RealDiskReads;
use crate::steps::StepContext;
use crate::steps::StepError;
use crate::steps::TemporaryKey;
use crate::steps::failure;
use crate::steps::failure::erased_and_unfinished;
use crate::steps::write_image::CopyControl;

pub(super) type LiveContext = StepContext<RealRunner, RealDevices>;

pub struct LiveSteps {
    pub(super) ctx: LiveContext,
    pub(super) paths: LivePaths,
    pub(super) iso_build: String,
    pub(super) log: InstallLog,
    pub(super) beside: BesideState,
    pub(super) plans: StdMutex<PlansSeen>,
    pub(super) session: Mutex<Option<Session>>,
    pub(super) journal: Mutex<Option<DiskJournal>>,
    pub(super) temporary_key: Mutex<Option<TemporaryKey>>,
    pub(super) found: Mutex<Option<FoundInstall>>,
    pub(super) repair_writable: Mutex<Vec<String>>,
    pub(super) copy: CopyControl,
}

impl LiveSteps {
    pub(super) fn new(
        paths: LivePaths,
        iso_build: String,
        log: InstallLog,
        found: Option<FoundInstall>,
    ) -> Self {
        Self {
            ctx: live_context(&paths),
            paths,
            iso_build,
            log,
            beside: BesideState::new(),
            plans: StdMutex::new(PlansSeen::default()),
            session: Mutex::new(None),
            journal: Mutex::new(None),
            temporary_key: Mutex::new(None),
            found: Mutex::new(found),
            repair_writable: Mutex::new(Vec::new()),
            copy: CopyControl::default(),
        }
    }

    pub(super) async fn session_for(
        &self,
        install: &Confirmed,
        effect: &DiskEffect,
    ) -> Result<MutexGuard<'_, Option<Session>>, StepError> {
        let session = self.session.lock().await;
        let ours = session
            .as_ref()
            .is_some_and(|held| held.digest == install.plan.digest);
        if ours {
            Ok(session)
        } else {
            Err(no_session(effect))
        }
    }

    pub(super) async fn logged<T>(
        &self,
        step: Step,
        install: &Confirmed,
        work: impl Future<Output = Result<T, StepError>>,
    ) -> Result<T, StepError> {
        self.log.started(step);
        let result = match work.await {
            Ok(value) => Ok(value),
            Err(error) => Err(self.told_exactly(step, install, error).await),
        };
        self.log.finished(step, &result);
        result
    }

    async fn told_exactly(&self, step: Step, install: &Confirmed, error: StepError) -> StepError {
        let windows_esp = self.windows_esp_written().await;
        exact_account(step, error, &install.plan.body, windows_esp.as_ref())
    }
}

pub(crate) fn exact_account(
    step: Step,
    error: StepError,
    plan: &PlanBody,
    windows_esp: Option<&EspWritten>,
) -> StepError {
    if error.disk_effect != erased_and_unfinished() {
        return error;
    }
    failure::told_for_plan(step, error, plan, windows_esp)
}

pub(super) fn live_context(paths: &LivePaths) -> LiveContext {
    StepContext {
        runner: RealRunner,
        devices: RealDevices,
        system: SystemView::live(),
        disks: Arc::new(RealDiskReads),
        efivars: Arc::new(Efivarfs::live()),
        logind: Arc::new(Logind),
        work_dir: paths.work.clone(),
    }
}

pub(super) fn the_session<'held>(
    session: &'held mut Option<Session>,
    effect: &DiskEffect,
) -> Result<&'held mut Session, StepError> {
    session.as_mut().ok_or_else(|| no_session(effect))
}

fn no_session(effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::DiskChanged, effect.clone()).because(FailureReason::NoInstallForPlan)
}

pub(super) fn journal_failed(error: &JournalError, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::ToolFailed, effect.clone()).with_line(error.to_string())
}

pub(super) fn remembered_plan(steps: &LiveSteps, plan: &Plan, sequence: u64) {
    steps
        .plans
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remember(plan, sequence);
}

pub(super) fn chosen_for(steps: &LiveSteps, plan: &Plan) -> Option<ChosenDisk> {
    steps
        .plans
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .chosen_for(plan)
}

impl InstallSteps for LiveSteps {
    async fn scan(&self) -> Result<Machine, StepError> {
        self.scan_now().await
    }

    async fn plan(&self, request: &PlanRequest) -> Result<Plan, PlanRefusal> {
        self.plan_now(request).await
    }

    async fn check_shrink(
        &self,
        target: &ShrinkTarget,
        progress: ProgressSink<'_>,
    ) -> Result<ShrinkBounds, Refusal> {
        plan::check_shrink_now(&self.ctx, &self.beside, target, progress).await
    }

    async fn typable_characters(&self, keymap: &str) -> Option<TypableSet> {
        self.typable_in(keymap).await
    }

    async fn preflight(&self, install: &Confirmed) -> Result<(), StepError> {
        self.logged(Step::Preflight, install, self.prepare(install))
            .await
    }

    async fn shrink(
        &self,
        install: &Confirmed,
        progress: ProgressSink<'_>,
    ) -> Result<(), StepError> {
        self.logged(
            Step::Shrink,
            install,
            self.shrink_neighbour(install, progress),
        )
        .await
    }

    async fn partition(&self, install: &Confirmed) -> Result<(), StepError> {
        self.logged(Step::Partition, install, self.partition_disk(install))
            .await
    }

    async fn format(&self, install: &Confirmed) -> Result<(), StepError> {
        self.logged(Step::Format, install, self.format_root(install))
            .await
    }

    async fn write_image(
        &self,
        install: &Confirmed,
        progress: ProgressSink<'_>,
    ) -> Result<(), StepError> {
        self.logged(
            Step::WriteImage,
            install,
            self.write_root(install, progress),
        )
        .await
    }

    async fn enrol_keys(
        &self,
        install: &Confirmed,
        passphrase: &Secret,
    ) -> Result<Secret, StepError> {
        self.logged(Step::Keys, install, self.enrol(install, passphrase))
            .await
    }

    async fn replace_passphrase(
        &self,
        install: &Confirmed,
        old: &Secret,
        new: &Secret,
    ) -> Result<(), StepError> {
        self.logged(Step::Keys, install, self.replace_key(install, old, new))
            .await
    }

    async fn apply_answers(
        &self,
        install: &Confirmed,
        answers: &FinalAnswers,
    ) -> Result<(), StepError> {
        self.logged(Step::ApplyAnswers, install, self.apply(install, answers))
            .await
    }

    async fn machine_packages(&self, install: &Confirmed) -> Result<(), StepError> {
        self.logged(Step::MachinePackages, install, self.packages(install))
            .await
    }

    async fn boot_setup(&self, install: &Confirmed) -> Result<(), StepError> {
        self.logged(Step::BootSetup, install, self.boot(install))
            .await
    }

    async fn checks(&self, install: &Confirmed) -> Result<(), StepError> {
        self.logged(Step::Checks, install, self.check(install))
            .await
    }

    async fn firmware_entry(&self, install: &Confirmed) -> Result<(), StepError> {
        self.logged(Step::FirmwareEntry, install, self.entry(install))
            .await
    }

    async fn finalize(&self, install: &Confirmed) -> Result<(), StepError> {
        self.logged(Step::Finalize, install, self.finish(install))
            .await
    }

    async fn roll_back(&self, install: &Confirmed) -> Result<DiskEffect, StepError> {
        self.undo(install).await
    }

    async fn resolve_unfinished(
        &self,
        found: &UnfinishedInstall,
        action: UnfinishedAction,
    ) -> Result<DiskEffect, StepError> {
        self.resolve(found, action).await
    }

    async fn medium_check(&self) -> Result<(), StepError> {
        self.medium_check_now().await
    }

    async fn log_targets(&self, in_use: &[DiskId]) -> Result<Vec<LogTarget>, StepError> {
        self.log_targets_now(in_use).await
    }

    async fn save_log(&self, to: &str, in_use: &[DiskId]) -> Result<(), StepError> {
        self.copy_log_to(to, in_use).await
    }

    async fn power(&self, action: PowerAction) -> Result<(), StepError> {
        self.power_now(action).await
    }

    async fn try_mars(&self) -> Result<(), StepError> {
        self.try_mars_now().await
    }
}
