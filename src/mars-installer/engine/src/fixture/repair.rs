use mars_install_proto::DiskEffect;
use mars_install_proto::FoundMars;
use mars_install_proto::Progress;
use mars_install_proto::RepairJob;
use mars_install_proto::Secret;
use mars_install_proto::UndoPoint;
use mars_install_proto::UndoWhen;
use mars_install_proto::UnlockedMars;
use serde::Deserialize;
use tokio::time;

use super::steps::FixtureSteps;
use crate::state::ProgressSink;
use crate::state::RepairSteps;
use crate::state::TerminalClose;
use crate::state::UnlockFailed;
use crate::state::VtSink;
use crate::steps::StepError;
use mars_install_proto::ErrorCode;

const REINSTALL_UNITS: u64 = 100;
const REINSTALL_TICKS: u64 = 20;
const FIRST_FREE_CONSOLE: u8 = 3;

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct RepairFile {
    pub(super) found: Vec<FoundMars>,
    pub(super) passphrase: String,
    pub(super) hibernated: bool,
    pub(super) undo_points: Vec<UndoPoint>,
    pub(super) fails: Option<RepairJob>,
}

impl FixtureSteps {
    async fn repair_task(
        &self,
        job: RepairJob,
        mars: &UnlockedMars,
    ) -> Result<UnlockedMars, StepError> {
        time::sleep(self.timing.step()).await;
        if self.repair.fails == Some(job) {
            return Err(StepError {
                code: ErrorCode::ToolFailed,
                disk_effect: DiskEffect::Untouched,
                detail: None,
            });
        }
        Ok(mars.clone())
    }
}

impl RepairSteps for FixtureSteps {
    async fn find_mars(&self) -> Result<Vec<FoundMars>, StepError> {
        time::sleep(self.timing.scan()).await;
        Ok(self.repair.found.clone())
    }

    async fn unlock(
        &self,
        mars: &FoundMars,
        secret: Option<&Secret>,
    ) -> Result<UnlockedMars, UnlockFailed> {
        time::sleep(self.timing.step()).await;
        let opens = !mars.encrypted
            || secret.is_some_and(|secret| secret.expose() == self.repair.passphrase);
        if !opens {
            return Err(UnlockFailed::WrongSecret);
        }
        Ok(UnlockedMars {
            disk: mars.disk.clone(),
            hibernated: self.repair.hibernated,
            undo_points: self.repair.undo_points.clone(),
        })
    }

    async fn fix_startup(&self, mars: &UnlockedMars) -> Result<UnlockedMars, StepError> {
        self.repair_task(RepairJob::FixStartup, mars).await
    }

    async fn undo_to(
        &self,
        mars: &UnlockedMars,
        _snapshot: u32,
        _when: UndoWhen,
    ) -> Result<UnlockedMars, StepError> {
        self.repair_task(RepairJob::UndoToSnapshot, mars).await
    }

    async fn reinstall_keeping_files(
        &self,
        mars: &UnlockedMars,
        progress: ProgressSink<'_>,
    ) -> Result<UnlockedMars, StepError> {
        for tick in 1..=REINSTALL_TICKS {
            time::sleep(self.timing.tick()).await;
            progress(Progress {
                done: REINSTALL_UNITS * tick / REINSTALL_TICKS,
                total: REINSTALL_UNITS,
            });
        }
        self.repair_task(RepairJob::ReinstallKeepFiles, mars).await
    }

    async fn open_terminal(
        &self,
        _mars: &UnlockedMars,
        opened_on: VtSink<'_>,
        close: TerminalClose,
    ) -> Result<(), StepError> {
        time::sleep(self.timing.step()).await;
        opened_on(FIRST_FREE_CONSOLE);
        close.await.ok();
        time::sleep(self.timing.tick()).await;
        Ok(())
    }

    async fn lock(&self, _mars: &UnlockedMars) -> Result<(), StepError> {
        time::sleep(self.timing.tick()).await;
        Ok(())
    }
}
