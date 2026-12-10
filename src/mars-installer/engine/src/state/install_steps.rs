use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::InstallKind;
use mars_install_proto::LogTarget;
use mars_install_proto::Machine;
use mars_install_proto::Plan;
use mars_install_proto::PlanKind;
use mars_install_proto::Progress;
use mars_install_proto::Refusal;
use mars_install_proto::Secret;
use mars_install_proto::UnfinishedAction;
use mars_install_proto::UnfinishedInstall;

use super::RepairSteps;
use crate::answers::FinalAnswers;
use crate::answers::TypableSet;
use crate::steps::StepError;

pub type ProgressSink<'report> = &'report (dyn Fn(Progress) + Send + Sync);

pub trait NetworkSteps: Send + Sync + 'static {
    fn connected_wifi(&self) -> impl Future<Output = Option<String>> + Send;
}

pub trait InstallSteps: RepairSteps + NetworkSteps {
    fn scan(&self) -> impl Future<Output = Result<Machine, StepError>> + Send;
    fn plan(&self, request: &PlanRequest)
    -> impl Future<Output = Result<Plan, PlanRefusal>> + Send;
    fn check_shrink(
        &self,
        target: &ShrinkTarget,
        progress: ProgressSink<'_>,
    ) -> impl Future<Output = Result<ShrinkBounds, Refusal>> + Send;
    fn typable_characters(&self, keymap: &str) -> impl Future<Output = Option<TypableSet>> + Send;
    fn medium_check(&self) -> impl Future<Output = Result<(), StepError>> + Send;
    fn log_targets(
        &self,
        in_use: &[DiskId],
    ) -> impl Future<Output = Result<Vec<LogTarget>, StepError>> + Send;

    fn preflight(&self, install: &Confirmed) -> impl Future<Output = Result<(), StepError>> + Send;
    fn shrink(
        &self,
        install: &Confirmed,
        progress: ProgressSink<'_>,
    ) -> impl Future<Output = Result<(), StepError>> + Send;
    fn partition(&self, install: &Confirmed) -> impl Future<Output = Result<(), StepError>> + Send;
    fn format(&self, install: &Confirmed) -> impl Future<Output = Result<(), StepError>> + Send;
    fn write_image(
        &self,
        install: &Confirmed,
        progress: ProgressSink<'_>,
    ) -> impl Future<Output = Result<(), StepError>> + Send;
    fn enrol_keys(
        &self,
        install: &Confirmed,
        passphrase: &Secret,
    ) -> impl Future<Output = Result<Secret, StepError>> + Send;
    fn replace_passphrase(
        &self,
        install: &Confirmed,
        old: &Secret,
        new: &Secret,
    ) -> impl Future<Output = Result<(), StepError>> + Send;
    fn apply_answers(
        &self,
        install: &Confirmed,
        answers: &FinalAnswers,
    ) -> impl Future<Output = Result<(), StepError>> + Send;
    fn machine_packages(
        &self,
        install: &Confirmed,
    ) -> impl Future<Output = Result<(), StepError>> + Send;
    fn boot_setup(&self, install: &Confirmed)
    -> impl Future<Output = Result<(), StepError>> + Send;
    fn checks(&self, install: &Confirmed) -> impl Future<Output = Result<(), StepError>> + Send;
    fn firmware_entry(
        &self,
        install: &Confirmed,
    ) -> impl Future<Output = Result<(), StepError>> + Send;
    fn finalize(&self, install: &Confirmed) -> impl Future<Output = Result<(), StepError>> + Send;
    fn roll_back(
        &self,
        install: &Confirmed,
    ) -> impl Future<Output = Result<DiskEffect, StepError>> + Send;

    fn resolve_unfinished(
        &self,
        found: &UnfinishedInstall,
        action: UnfinishedAction,
    ) -> impl Future<Output = Result<DiskEffect, StepError>> + Send;
    fn save_log(
        &self,
        to: &str,
        in_use: &[DiskId],
    ) -> impl Future<Output = Result<(), StepError>> + Send;
    fn try_mars(&self) -> impl Future<Output = Result<(), StepError>> + Send;
    fn forget_install(&self, install: &Confirmed) -> impl Future<Output = ()> + Send;
    fn power(&self, action: PowerAction) -> impl Future<Output = Result<(), StepError>> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanRequest {
    pub disk: DiskId,
    pub sequence: u64,
    pub kind: PlanKind,
    pub encrypt: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanRefusal {
    NotOffered,
    DiskGone,
    DiskChanged,
    CantRead,
    Refused(Refusal),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShrinkTarget {
    pub disk: DiskId,
    pub sequence: u64,
    pub partition: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShrinkBounds {
    pub min_keep_bytes: u64,
    pub max_keep_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAction {
    Restart,
    PowerOff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmed {
    pub plan: Plan,
    pub kind: PlanKind,
}

impl Confirmed {
    #[must_use]
    pub fn shrinks(&self) -> bool {
        matches!(self.kind, PlanKind::Shrink { .. })
    }

    #[must_use]
    pub fn encrypts(&self) -> bool {
        self.plan.body.encrypt
    }

    #[must_use]
    pub fn erases_the_disk(&self) -> bool {
        self.kind == PlanKind::Whole
    }

    #[must_use]
    pub fn install_kind(&self) -> InstallKind {
        if self.erases_the_disk() {
            InstallKind::WholeDisk
        } else {
            InstallKind::Beside
        }
    }
}
