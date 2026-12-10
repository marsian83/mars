use std::collections::BTreeMap;
use std::sync::Arc;

use mars_install_proto::BitlockerAck;
use mars_install_proto::Disk;
use mars_install_proto::DiskEffect;
use mars_install_proto::EngineMsg;
use mars_install_proto::Failure;
use mars_install_proto::Machine;
use mars_install_proto::Phase;
use mars_install_proto::Plan;
use mars_install_proto::PlanKind;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Secret;
use mars_install_proto::Step;
use mars_install_proto::StepStatus;
use mars_install_proto::UnfinishedInstall;

use super::Command;
use super::Confirmed;
use super::Effect;
use super::Event;
use super::Job;
use super::PowerAction;
use super::Requester;
use super::RunId;
use super::effect::Audience;
use super::failure::error_code;
use super::repair::Repair;
use super::resume::Resume;
use super::validity;
use crate::answers::AnswerBook;
use crate::answers::AnswerRules;
use crate::steps::StepError;

pub struct Install {
    pub(super) rules: AnswerRules,
    pub(super) phase: Phase,
    pub(super) answers: AnswerBook,
    pub(super) survey: Survey,
    pub(super) work: Option<Work>,
    pub(super) stopped: Option<Stopped>,
    pub(super) unfinished: Option<UnfinishedInstall>,
    pub(super) repair: Option<Repair>,
    pub(super) disk_effect: DiskEffect,
    pub(super) waiting: bool,
    runs_started: u64,
}

#[derive(Default)]
pub(super) struct Survey {
    pub(super) scan: Option<Machine>,
    pub(super) scanning: bool,
    pub(super) planning: bool,
    pub(super) plan: Option<CurrentPlan>,
    pub(super) plans_made: u64,
}

pub(super) struct CurrentPlan {
    pub(super) id: u64,
    pub(super) plan: Plan,
    pub(super) kind: PlanKind,
    pub(super) bitlocker_ack: Option<BitlockerAck>,
    pub(super) disk_seen: Option<Disk>,
}

pub(super) struct Work {
    pub(super) run: RunId,
    pub(super) install: Arc<Confirmed>,
    pub(super) board: BTreeMap<Step, StepStatus>,
    pub(super) keys: Keys,
    pub(super) finish_pressed: bool,
}

#[derive(Default)]
pub(super) struct Keys {
    pub(super) enrolled: Option<Arc<Secret>>,
    pub(super) busy: bool,
    pub(super) recovery: Recovery,
    pub(super) unsaved_recovery_key: Option<Secret>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Recovery {
    #[default]
    NotShown,
    Shown,
    Saved,
}

pub(super) struct Stopped {
    pub(super) failure: Failure,
    pub(super) resume: Resume,
}

impl Work {
    pub(super) fn new(run: RunId, install: Arc<Confirmed>) -> Self {
        let board = Step::ALL
            .into_iter()
            .map(|step| (step, first_status(&install, step)))
            .collect();
        Self {
            run,
            install,
            board,
            keys: Keys::default(),
            finish_pressed: false,
        }
    }

    pub(super) fn status(&self, step: Step) -> Option<StepStatus> {
        self.board.get(&step).copied()
    }

    pub(super) fn has_finished(&self, step: Step) -> bool {
        self.status(step) == Some(StepStatus::Done)
    }

    pub(super) fn set_pending(&mut self, steps: impl IntoIterator<Item = Step>) {
        for step in steps {
            if self.status(step) != Some(StepStatus::Skipped) {
                self.board.insert(step, StepStatus::Pending);
            }
        }
    }
}

fn first_status(install: &Confirmed, step: Step) -> StepStatus {
    let skipped = match step {
        Step::Shrink => !install.shrinks(),
        Step::Keys => !install.encrypts(),
        _ => false,
    };
    if skipped {
        StepStatus::Skipped
    } else {
        StepStatus::Pending
    }
}

impl Install {
    #[must_use]
    pub fn new(rules: AnswerRules, unfinished: Option<UnfinishedInstall>) -> Self {
        let phase = if unfinished.is_some() {
            Phase::Unfinished
        } else {
            Phase::Booting
        };
        Self {
            rules,
            phase,
            answers: AnswerBook::default(),
            survey: Survey::default(),
            work: None,
            stopped: None,
            unfinished,
            repair: None,
            disk_effect: DiskEffect::Untouched,
            waiting: false,
            runs_started: 0,
        }
    }

    pub(super) fn start(&mut self) -> Vec<Effect> {
        self.scan_again().into_iter().collect()
    }

    pub(super) fn handle(&mut self, requester: Requester, command: Command) -> Vec<Effect> {
        if self.waiting {
            return refuse(requester, RequestRefusal::Busy);
        }
        if !validity::accepts(self, command.kind()) {
            return refuse(requester, RequestRefusal::WrongState);
        }
        match command {
            Command::Rescan => self.rescan(requester),
            Command::Plan(request) => self.plan(requester, request),
            Command::CheckShrink(target) => {
                vec![
                    Effect::Start(Job::CheckShrink { target }),
                    reply_ok(requester),
                ]
            }
            Command::Confirm(confirmation) => self.confirm(requester, &confirmation),
            Command::CheckPassphrase(value) => self.check_passphrase(requester, &value),
            Command::Answer(answer) => self.answer(requester, answer),
            Command::RecoveryKeySaved => self.recovery_key_saved(requester),
            Command::Finish => self.finish(requester),
            Command::Retry => self.retry(requester),
            Command::Cancel => self.cancel(requester),
            Command::Unfinished(action) => self.resolve_unfinished(requester, action),
            Command::Repair(action) => self.repair(requester, action),
            Command::SaveLog(to) => vec![Effect::Start(Job::SaveLog { requester, to })],
            Command::Restart => power(requester, PowerAction::Restart),
            Command::PowerOff => power(requester, PowerAction::PowerOff),
        }
    }

    pub(super) fn on_event(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Scanned { requester, result } => self.scanned(requester, result),
            Event::Planned {
                requester,
                request,
                result,
            } => self.planned(requester, &request, result),
            Event::ShrinkChecked { target, status } => vec![send_all(EngineMsg::ShrinkCheck {
                disk: target.disk,
                partition: target.partition,
                status,
            })],
            Event::KeymapRead { keymap, typable } => self.keymap_read(&keymap, typable),
            Event::Step { run, step, news } => self.step_news(run, step, news),
            Event::RecoveryKey { run, key } => self.recovery_key(run, key),
            Event::RolledBack { requester, result } => self.rolled_back(requester, result),
            Event::UnfinishedResolved {
                requester,
                action,
                result,
            } => self.unfinished_resolved(requester, action, result),
            Event::Answered { requester, result } => vec![reply_with(requester, result)],
            Event::MarsFound {
                requester,
                run,
                result,
            } => self.mars_found(requester, run, result),
            Event::Unlocked { requester, result } => self.unlocked(requester, result),
            Event::RepairProgress { run, progress } => {
                self.repair_progress(run, progress);
                Vec::new()
            }
            Event::Repaired { run, result } => {
                self.repaired(run, result);
                Vec::new()
            }
            Event::TerminalReady { requester, result } => self.terminal_ready(requester, result),
            Event::Locked { requester, result } => self.locked(requester, result),
        }
    }

    pub(super) fn next_run(&mut self) -> RunId {
        self.runs_started += 1;
        RunId(self.runs_started)
    }

    pub(super) fn scan_again(&mut self) -> Option<Effect> {
        if self.survey.scanning {
            return None;
        }
        self.survey.scanning = true;
        Some(Effect::Start(Job::Scan { requester: None }))
    }

    pub(super) fn finish_pressed(&self) -> bool {
        self.work.as_ref().is_some_and(|work| work.finish_pressed)
    }

    pub(super) fn unsaved_recovery_key(&self) -> Option<Secret> {
        let key = self.work.as_ref()?.keys.unsaved_recovery_key.as_ref()?;
        Some(Secret::new(key.expose().to_owned()))
    }

    pub(super) fn repair_task_running(&self) -> bool {
        self.repair.as_ref().is_some_and(Repair::task_running)
    }
}

fn power(requester: Requester, action: PowerAction) -> Vec<Effect> {
    vec![Effect::Start(Job::Power { requester, action })]
}

pub(super) fn reply_ok(to: Requester) -> Effect {
    Effect::Reply { to, refused: None }
}

pub(super) fn refuse(to: Requester, why: RequestRefusal) -> Vec<Effect> {
    vec![Effect::Reply {
        to,
        refused: Some(why),
    }]
}

pub(super) fn send_all(msg: EngineMsg) -> Effect {
    Effect::Send {
        to: Audience::All,
        msg,
    }
}

fn reply_with(to: Requester, result: Result<(), StepError>) -> Effect {
    Effect::Reply {
        to,
        refused: result.err().map(|error| RequestRefusal::StepFailed {
            error: error_code(error.code),
        }),
    }
}
