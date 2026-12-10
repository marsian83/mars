use mars_install_proto::Failure;
use mars_install_proto::FoundMars;
use mars_install_proto::RepairState;
use mars_install_proto::RepairTask;
use mars_install_proto::RepairTaskStatus;
use mars_install_proto::Terminal;
use mars_install_proto::UnlockedMars;
use tokio::sync::oneshot;

use super::Requester;
use super::RunId;

pub(super) struct Repair {
    pub(super) run: RunId,
    pub(super) looking: bool,
    pub(super) found: Vec<FoundMars>,
    pub(super) unlocked: Option<UnlockedMars>,
    pub(super) task: Option<RepairTask>,
    pub(super) restart_when_done: bool,
    pub(super) terminal: TerminalSession,
    pub(super) terminal_close: Option<oneshot::Sender<()>>,
    pub(super) terminal_closer: Option<Requester>,
    pub(super) terminal_failure: Option<Failure>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TerminalSession {
    NeverOpened,
    Opening,
    Open { vt: u8 },
    Closed { vt: Option<u8> },
}

impl Repair {
    pub(super) fn looking(run: RunId) -> Self {
        Self {
            run,
            looking: true,
            found: Vec::new(),
            unlocked: None,
            task: None,
            restart_when_done: false,
            terminal: TerminalSession::NeverOpened,
            terminal_close: None,
            terminal_closer: None,
            terminal_failure: None,
        }
    }

    pub(super) fn task_running(&self) -> bool {
        self.task
            .as_ref()
            .is_some_and(|task| matches!(task.status, RepairTaskStatus::Running { .. }))
    }

    pub(super) fn terminal_in_use(&self) -> bool {
        matches!(
            self.terminal,
            TerminalSession::Opening | TerminalSession::Open { .. }
        )
    }

    pub(super) fn occupied(&self) -> bool {
        self.task_running() || self.terminal_in_use()
    }

    pub(super) fn view(&self) -> RepairState {
        RepairState {
            looking: self.looking,
            found: self.found.clone(),
            unlocked: self.unlocked.clone(),
            task: self.task.clone(),
            terminal: self.terminal_view(),
        }
    }

    fn terminal_view(&self) -> Option<Terminal> {
        match self.terminal {
            TerminalSession::Open { vt } => Some(Terminal {
                open: true,
                vt,
                failed: None,
            }),
            TerminalSession::Closed { vt: Some(vt) } => Some(Terminal {
                open: false,
                vt,
                failed: self.terminal_failure.clone(),
            }),
            TerminalSession::NeverOpened
            | TerminalSession::Opening
            | TerminalSession::Closed { vt: None } => None,
        }
    }
}
