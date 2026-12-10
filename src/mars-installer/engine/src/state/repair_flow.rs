use std::mem;

use mars_install_proto::BusyKind;
use mars_install_proto::DiskId;
use mars_install_proto::FoundMars;
use mars_install_proto::Phase;
use mars_install_proto::Progress;
use mars_install_proto::RepairAction;
use mars_install_proto::RepairTask;
use mars_install_proto::RepairTaskStatus;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Secret;
use mars_install_proto::UndoWhen;
use mars_install_proto::UnlockedMars;
use tokio::sync::oneshot;

use super::Effect;
use super::Install;
use super::Job;
use super::PowerAction;
use super::Requester;
use super::RunId;
use super::UnlockFailed;
use super::failure::failure_of;
use super::failure::step_failed;
use super::install::refuse;
use super::install::reply_ok;
use super::repair::Repair;
use super::repair::TerminalSession;
use super::repair_steps::RepairOrder;
use super::resume::Resume;
use crate::steps::StepError;

impl Install {
    pub(super) fn repair(&mut self, requester: Requester, action: RepairAction) -> Vec<Effect> {
        match action {
            RepairAction::Start => self.start_repair(requester),
            RepairAction::Leave => self.leave_repair(requester),
            RepairAction::Unlock { disk, secret } => self.unlock(requester, &disk, secret),
            RepairAction::FixStartup => self.order_repair(requester, RepairOrder::FixStartup),
            RepairAction::UndoToSnapshot { snapshot, when } => {
                self.order_repair(requester, RepairOrder::UndoTo { snapshot, when })
            }
            RepairAction::ReinstallKeepFiles => {
                self.order_repair(requester, RepairOrder::ReinstallKeepingFiles)
            }
            RepairAction::OpenTerminal => self.open_terminal(requester),
            RepairAction::CloseTerminal => self.close_terminal(requester),
        }
    }

    fn start_repair(&mut self, requester: Requester) -> Vec<Effect> {
        if let Some(repair) = &self.repair
            && (repair.looking || repair.unlocked.is_some())
        {
            return refuse(requester, RequestRefusal::WrongState);
        }
        let run = self.next_run();
        self.repair = Some(Repair::looking(run));
        self.phase = Phase::Repairing;
        vec![Effect::Start(Job::FindMars { requester, run })]
    }

    pub(super) fn mars_found(
        &mut self,
        requester: Requester,
        run: RunId,
        result: Result<Vec<FoundMars>, StepError>,
    ) -> Vec<Effect> {
        let Some(repair) = self.repair.as_mut().filter(|repair| repair.run == run) else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        repair.looking = false;
        match result {
            Ok(found) => {
                repair.found = found;
                vec![reply_ok(requester)]
            }
            Err(error) => {
                repair.found = Vec::new();
                refuse(requester, step_failed(&error))
            }
        }
    }

    fn leave_repair(&mut self, requester: Requester) -> Vec<Effect> {
        let Some(repair) = &self.repair else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        if repair.looking || repair.occupied() {
            return refuse(requester, RequestRefusal::Busy);
        }
        let Some(mars) = repair.unlocked.clone() else {
            let mut effects = self.close_repair();
            effects.push(reply_ok(requester));
            return effects;
        };
        self.waiting = Some(BusyKind::Lock);
        vec![Effect::Start(Job::Lock { requester, mars })]
    }

    pub(super) fn locked(
        &mut self,
        requester: Requester,
        result: Result<(), StepError>,
    ) -> Vec<Effect> {
        self.waiting = None;
        match result {
            Ok(()) => {
                let mut effects = self.close_repair();
                effects.push(reply_ok(requester));
                effects
            }
            Err(error) => refuse(requester, step_failed(&error)),
        }
    }

    fn close_repair(&mut self) -> Vec<Effect> {
        self.repair = None;
        if self.unfinished.is_some() {
            self.phase = Phase::Unfinished;
            return Vec::new();
        }
        self.enter_survey()
    }

    fn unlock(
        &mut self,
        requester: Requester,
        disk: &DiskId,
        secret: Option<Secret>,
    ) -> Vec<Effect> {
        let Some(repair) = &self.repair else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        if repair.looking || repair.unlocked.is_some() {
            return refuse(requester, RequestRefusal::WrongState);
        }
        let Some(mars) = repair.found.iter().find(|mars| mars.disk == *disk) else {
            return refuse(requester, RequestRefusal::NotOffered);
        };
        if mars.encrypted && secret.is_none() {
            return refuse(requester, RequestRefusal::BadMessage);
        }
        let job = Job::Unlock {
            requester,
            mars: mars.clone(),
            secret,
        };
        self.waiting = Some(BusyKind::Unlock);
        vec![Effect::Start(job)]
    }

    pub(super) fn unlocked(
        &mut self,
        requester: Requester,
        result: Result<UnlockedMars, UnlockFailed>,
    ) -> Vec<Effect> {
        self.waiting = None;
        let Some(repair) = self.repair.as_mut() else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        match result {
            Ok(mars) => {
                repair.unlocked = Some(mars);
                vec![reply_ok(requester)]
            }
            Err(UnlockFailed::WrongSecret) => refuse(requester, RequestRefusal::WrongSecret),
            Err(UnlockFailed::Step(error)) => refuse(requester, step_failed(&error)),
        }
    }

    fn writable_mars(&self) -> Result<UnlockedMars, RequestRefusal> {
        let repair = self.repair.as_ref().ok_or(RequestRefusal::WrongState)?;
        if repair.occupied() {
            return Err(RequestRefusal::Busy);
        }
        let mars = repair.unlocked.as_ref().ok_or(RequestRefusal::WrongState)?;
        if mars.hibernated {
            return Err(RequestRefusal::MarsHibernated);
        }
        Ok(mars.clone())
    }

    fn order_repair(&mut self, requester: Requester, order: RepairOrder) -> Vec<Effect> {
        let mars = match self.writable_mars() {
            Ok(mars) => mars,
            Err(why) => return refuse(requester, why),
        };
        if let RepairOrder::UndoTo { snapshot, .. } = order
            && !mars
                .undo_points
                .iter()
                .any(|point| point.number == snapshot)
        {
            return refuse(requester, RequestRefusal::NotOffered);
        }
        let Some(repair) = self.repair.as_mut() else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        repair.task = Some(RepairTask {
            job: order.job(),
            status: RepairTaskStatus::Running { progress: None },
        });
        repair.restart_when_done = matches!(
            order,
            RepairOrder::UndoTo {
                when: UndoWhen::Now,
                ..
            }
        );
        vec![
            Effect::Start(Job::Repair {
                run: repair.run,
                mars,
                order,
            }),
            reply_ok(requester),
        ]
    }

    pub(super) fn repair_progress(&mut self, run: RunId, progress: Progress) {
        let Some(task) = self.current_task(run) else {
            return;
        };
        if matches!(task.status, RepairTaskStatus::Running { .. }) {
            task.status = RepairTaskStatus::Running {
                progress: Some(progress),
            };
        }
    }

    pub(super) fn repaired(
        &mut self,
        run: RunId,
        result: Result<UnlockedMars, StepError>,
    ) -> Vec<Effect> {
        let Some(repair) = self.repair.as_mut().filter(|repair| repair.run == run) else {
            return Vec::new();
        };
        let Some(task) = repair.task.as_mut() else {
            return Vec::new();
        };
        let restart = mem::take(&mut repair.restart_when_done);
        match result {
            Ok(mars) => {
                repair.unlocked = Some(mars);
                task.status = RepairTaskStatus::Done;
                if restart && self.saving_log {
                    self.restart_after_log = true;
                } else if restart {
                    return self.power(None, PowerAction::Restart);
                }
            }
            Err(error) => {
                task.status = RepairTaskStatus::Failed {
                    failure: failure_of(None, error, Resume::Nothing),
                };
            }
        }
        Vec::new()
    }

    pub(super) fn restart_failed(&mut self, result: Result<(), StepError>) {
        let Err(error) = result else {
            return;
        };
        let Some(task) = self.repair.as_mut().and_then(|repair| repair.task.as_mut()) else {
            return;
        };
        task.status = RepairTaskStatus::Failed {
            failure: failure_of(None, error, Resume::Nothing),
        };
    }

    fn current_task(&mut self, run: RunId) -> Option<&mut RepairTask> {
        self.repair
            .as_mut()
            .filter(|repair| repair.run == run)?
            .task
            .as_mut()
    }

    fn open_terminal(&mut self, requester: Requester) -> Vec<Effect> {
        let mars = match self.writable_mars() {
            Ok(mars) => mars,
            Err(why) => return refuse(requester, why),
        };
        let Some(repair) = self.repair.as_mut() else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        let (close_now, close) = oneshot::channel();
        repair.terminal = TerminalSession::Opening;
        repair.terminal_close = Some(close_now);
        repair.terminal_closer = None;
        repair.terminal_failure = None;
        vec![Effect::Start(Job::OpenTerminal {
            requester,
            run: repair.run,
            mars,
            close,
        })]
    }

    fn close_terminal(&mut self, requester: Requester) -> Vec<Effect> {
        let Some(repair) = self.repair.as_mut() else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        if !repair.terminal_in_use() {
            return refuse(requester, RequestRefusal::WrongState);
        }
        let Some(close_now) = repair.terminal_close.take() else {
            return refuse(requester, RequestRefusal::Busy);
        };
        repair.terminal_closer = Some(requester);
        signal_if_listening(close_now);
        Vec::new()
    }

    pub(super) fn terminal_opened(
        &mut self,
        requester: Requester,
        run: RunId,
        vt: u8,
    ) -> Vec<Effect> {
        let Some(repair) = self.repair.as_mut().filter(|repair| repair.run == run) else {
            return Vec::new();
        };
        repair.terminal = TerminalSession::Open { vt };
        vec![reply_ok(requester)]
    }

    pub(super) fn terminal_closed(
        &mut self,
        requester: Requester,
        run: RunId,
        result: Result<(), StepError>,
    ) -> Vec<Effect> {
        let Some(repair) = self.repair.as_mut().filter(|repair| repair.run == run) else {
            return Vec::new();
        };
        let refused = result.as_ref().err().map(step_failed);
        let mut replies: Vec<Effect> = repair
            .terminal_closer
            .take()
            .map(|closer| Effect::Reply {
                to: closer,
                refused: refused.clone(),
            })
            .into_iter()
            .collect();
        repair.terminal_close = None;
        let failure = result
            .err()
            .map(|error| failure_of(None, error, Resume::Nothing));
        match repair.terminal {
            TerminalSession::Open { vt } => {
                repair.terminal = TerminalSession::Closed { vt: Some(vt) };
                repair.terminal_failure = failure;
            }
            TerminalSession::Opening => {
                repair.terminal = TerminalSession::Closed { vt: None };
                replies.push(Effect::Reply {
                    to: requester,
                    refused,
                });
            }
            TerminalSession::NeverOpened | TerminalSession::Closed { .. } => {}
        }
        replies
    }
}

fn signal_if_listening(close_now: oneshot::Sender<()>) {
    close_now.send(()).ok();
}
