use mars_install_proto::DiskId;
use mars_install_proto::FoundMars;
use mars_install_proto::Phase;
use mars_install_proto::Progress;
use mars_install_proto::RepairAction;
use mars_install_proto::RepairTask;
use mars_install_proto::RepairTaskStatus;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Secret;
use mars_install_proto::Terminal;
use mars_install_proto::UnlockedMars;

use super::Effect;
use super::Install;
use super::Job;
use super::Requester;
use super::RunId;
use super::UnlockFailed;
use super::failure::error_code;
use super::failure::failure_of;
use super::install::refuse;
use super::install::reply_ok;
use super::repair::Repair;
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
                refuse_failed(requester, &error)
            }
        }
    }

    fn leave_repair(&mut self, requester: Requester) -> Vec<Effect> {
        let Some(repair) = &self.repair else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        if repair.looking || repair.task_running() {
            return refuse(requester, RequestRefusal::Busy);
        }
        let Some(mars) = repair.unlocked.clone() else {
            self.close_repair();
            return vec![reply_ok(requester)];
        };
        self.waiting = true;
        vec![Effect::Start(Job::Lock { requester, mars })]
    }

    pub(super) fn locked(
        &mut self,
        requester: Requester,
        result: Result<(), StepError>,
    ) -> Vec<Effect> {
        self.waiting = false;
        match result {
            Ok(()) => {
                self.close_repair();
                vec![reply_ok(requester)]
            }
            Err(error) => refuse_failed(requester, &error),
        }
    }

    fn close_repair(&mut self) {
        self.repair = None;
        self.phase = if self.unfinished.is_some() {
            Phase::Unfinished
        } else {
            self.survey_phase()
        };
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
        let job = Job::Unlock {
            requester,
            mars: mars.clone(),
            secret,
        };
        self.waiting = true;
        vec![Effect::Start(job)]
    }

    pub(super) fn unlocked(
        &mut self,
        requester: Requester,
        result: Result<UnlockedMars, UnlockFailed>,
    ) -> Vec<Effect> {
        self.waiting = false;
        let Some(repair) = self.repair.as_mut() else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        match result {
            Ok(mars) => {
                repair.unlocked = Some(mars);
                vec![reply_ok(requester)]
            }
            Err(UnlockFailed::WrongSecret) => refuse(requester, RequestRefusal::WrongSecret),
            Err(UnlockFailed::Step(error)) => refuse_failed(requester, &error),
        }
    }

    fn writable_mars(&self) -> Result<UnlockedMars, RequestRefusal> {
        let repair = self.repair.as_ref().ok_or(RequestRefusal::WrongState)?;
        if repair.task_running() {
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

    pub(super) fn repaired(&mut self, run: RunId, result: Result<UnlockedMars, StepError>) {
        let Some(repair) = self.repair.as_mut().filter(|repair| repair.run == run) else {
            return;
        };
        let Some(task) = repair.task.as_mut() else {
            return;
        };
        task.status = match result {
            Ok(mars) => {
                repair.unlocked = Some(mars);
                RepairTaskStatus::Done
            }
            Err(error) => RepairTaskStatus::Failed {
                failure: failure_of(None, error, Resume::Nothing),
            },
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
        self.waiting = true;
        vec![Effect::Start(Job::OpenTerminal { requester, mars })]
    }

    pub(super) fn terminal_ready(
        &mut self,
        requester: Requester,
        result: Result<Terminal, StepError>,
    ) -> Vec<Effect> {
        self.waiting = false;
        let Some(repair) = self.repair.as_mut() else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        match result {
            Ok(terminal) => {
                repair.terminal = Some(terminal);
                vec![reply_ok(requester)]
            }
            Err(error) => refuse_failed(requester, &error),
        }
    }
}

fn refuse_failed(requester: Requester, error: &StepError) -> Vec<Effect> {
    refuse(
        requester,
        RequestRefusal::StepFailed {
            error: error_code(error.code),
        },
    )
}
