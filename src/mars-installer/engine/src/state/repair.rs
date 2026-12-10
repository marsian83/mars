use mars_install_proto::FoundMars;
use mars_install_proto::RepairState;
use mars_install_proto::RepairTask;
use mars_install_proto::RepairTaskStatus;
use mars_install_proto::Terminal;
use mars_install_proto::UnlockedMars;

use super::RunId;

pub(super) struct Repair {
    pub(super) run: RunId,
    pub(super) looking: bool,
    pub(super) found: Vec<FoundMars>,
    pub(super) unlocked: Option<UnlockedMars>,
    pub(super) task: Option<RepairTask>,
    pub(super) terminal: Option<Terminal>,
}

impl Repair {
    pub(super) fn looking(run: RunId) -> Self {
        Self {
            run,
            looking: true,
            found: Vec::new(),
            unlocked: None,
            task: None,
            terminal: None,
        }
    }

    pub(super) fn task_running(&self) -> bool {
        self.task
            .as_ref()
            .is_some_and(|task| matches!(task.status, RepairTaskStatus::Running { .. }))
    }

    pub(super) fn view(&self) -> RepairState {
        RepairState {
            looking: self.looking,
            found: self.found.clone(),
            unlocked: self.unlocked.clone(),
            task: self.task.clone(),
            terminal: self.terminal.clone(),
        }
    }
}
