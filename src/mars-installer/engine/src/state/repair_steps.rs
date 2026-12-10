use mars_install_proto::FoundMars;
use mars_install_proto::RepairJob;
use mars_install_proto::Secret;
use mars_install_proto::UndoWhen;
use mars_install_proto::UnlockedMars;
use tokio::sync::oneshot;

use super::ProgressSink;
use crate::steps::StepError;

pub type VtSink<'report> = &'report (dyn Fn(u8) + Send + Sync);
pub type TerminalClose = oneshot::Receiver<()>;

pub trait RepairSteps: Send + Sync + 'static {
    fn find_mars(&self) -> impl Future<Output = Result<Vec<FoundMars>, StepError>> + Send;
    fn unlock(
        &self,
        mars: &FoundMars,
        secret: Option<&Secret>,
    ) -> impl Future<Output = Result<UnlockedMars, UnlockFailed>> + Send;
    fn fix_startup(
        &self,
        mars: &UnlockedMars,
    ) -> impl Future<Output = Result<UnlockedMars, StepError>> + Send;
    fn undo_to(
        &self,
        mars: &UnlockedMars,
        snapshot: u32,
        when: UndoWhen,
    ) -> impl Future<Output = Result<UnlockedMars, StepError>> + Send;
    fn reinstall_keeping_files(
        &self,
        mars: &UnlockedMars,
        progress: ProgressSink<'_>,
    ) -> impl Future<Output = Result<UnlockedMars, StepError>> + Send;
    fn open_terminal(
        &self,
        mars: &UnlockedMars,
        opened_on: VtSink<'_>,
        close: TerminalClose,
    ) -> impl Future<Output = Result<(), StepError>> + Send;
    fn lock(&self, mars: &UnlockedMars) -> impl Future<Output = Result<(), StepError>> + Send;
}

#[derive(Debug)]
pub enum UnlockFailed {
    WrongSecret,
    Step(StepError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RepairOrder {
    FixStartup,
    UndoTo { snapshot: u32, when: UndoWhen },
    ReinstallKeepingFiles,
}

impl RepairOrder {
    #[must_use]
    pub(super) fn job(self) -> RepairJob {
        match self {
            Self::FixStartup => RepairJob::FixStartup,
            Self::UndoTo { .. } => RepairJob::UndoToSnapshot,
            Self::ReinstallKeepingFiles => RepairJob::ReinstallKeepFiles,
        }
    }
}
