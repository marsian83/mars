use std::collections::BTreeMap;
use std::sync::Arc;

use mars_install_proto::BitlockerAck;
use mars_install_proto::BusyKind;
use mars_install_proto::Disk;
use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::EngineMsg;
use mars_install_proto::Failure;
use mars_install_proto::LogTarget;
use mars_install_proto::Machine;
use mars_install_proto::MediumCheck;
use mars_install_proto::Phase;
use mars_install_proto::Plan;
use mars_install_proto::PlanKind;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Secret;
use mars_install_proto::ShrinkCheckStatus;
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
use super::failure::step_failed;
use super::repair::Repair;
use super::resume::Resume;
use super::validity;
use crate::answers::AnswerBook;
use crate::answers::AnswerRules;
use crate::answers::suggested_names;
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
    pub(super) medium: MediumCheck,
    pub(super) waiting: Option<BusyKind>,
    runs_started: u64,
}

#[derive(Default)]
pub(super) struct Survey {
    pub(super) scan: Option<Machine>,
    pub(super) scanning: bool,
    pub(super) planning: bool,
    pub(super) plan: Option<CurrentPlan>,
    pub(super) plans_made: u64,
    pub(super) shrink_checks: BTreeMap<String, ShrinkCheck>,
    pub(super) log_targets: LogTargets,
}

pub(super) struct ShrinkCheck {
    pub(super) run: RunId,
    pub(super) status: ShrinkCheckStatus,
}

#[derive(Default)]
pub(super) struct LogTargets {
    pub(super) offered: Vec<LogTarget>,
    pub(super) asked: Option<AskedLogTargets>,
    pub(super) stale: bool,
}

pub(super) struct AskedLogTargets {
    pub(super) run: RunId,
    pub(super) in_use: Vec<DiskId>,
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
    pub(super) changing_to: Option<Arc<Secret>>,
    pub(super) recovery: Recovery,
    pub(super) unsaved_recovery_key: Option<Secret>,
}

impl Keys {
    pub(super) fn busy(&self) -> bool {
        self.changing_to.is_some()
    }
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
            medium: MediumCheck::Checking,
            waiting: None,
            runs_started: 0,
        }
    }

    pub(super) fn start(&mut self) -> Vec<Effect> {
        let mut effects = vec![Effect::Start(Job::CheckMedium)];
        effects.extend(self.scan_again());
        effects
    }

    pub(super) fn handle(&mut self, requester: Requester, command: Command) -> Vec<Effect> {
        let mut effects = self.take_command(requester, command);
        effects.extend(self.refresh_log_targets());
        effects
    }

    pub(super) fn on_event(&mut self, event: Event) -> Vec<Effect> {
        let mut effects = self.take_event(event);
        effects.extend(self.refresh_log_targets());
        effects
    }

    fn take_command(&mut self, requester: Requester, command: Command) -> Vec<Effect> {
        if self.waiting.is_some() {
            return refuse(requester, RequestRefusal::Busy);
        }
        if !validity::accepts(self, command.kind()) {
            return refuse(requester, RequestRefusal::WrongState);
        }
        match command {
            Command::Rescan => self.rescan(requester),
            Command::Plan(request) => self.plan(requester, request),
            Command::CheckShrink(target) => self.check_shrink(requester, target),
            Command::Confirm(confirmation) => self.confirm(requester, &confirmation),
            Command::CheckPassphrase(value) => self.check_passphrase(requester, &value),
            Command::SuggestNames(full_name) => suggest_names(requester, &full_name),
            Command::Answer(answer) => self.answer(requester, answer),
            Command::RecoveryKeySaved => self.recovery_key_saved(requester),
            Command::Finish => self.finish(requester),
            Command::Retry => self.retry(requester),
            Command::Cancel => self.cancel(requester),
            Command::Unfinished(action) => self.resolve_unfinished(requester, action),
            Command::Repair(action) => self.repair(requester, action),
            Command::SaveLog(to) => {
                let in_use = self.disks_in_use();
                vec![Effect::Start(Job::SaveLog {
                    requester,
                    to,
                    in_use,
                })]
            }
            Command::TryMars => vec![Effect::Start(Job::TryMars { requester })],
            Command::Restart => self.power(requester, PowerAction::Restart),
            Command::PowerOff => self.power(requester, PowerAction::PowerOff),
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "it is the one dispatch from each event to its handler, one arm each"
    )]
    fn take_event(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::Scanned { requester, result } => self.scanned(requester, result),
            Event::Planned {
                requester,
                request,
                result,
            } => self.planned(requester, &request, *result),
            Event::ShrinkChecked {
                run,
                target,
                status,
            } => {
                self.shrink_checked(run, &target, status);
                Vec::new()
            }
            Event::MediumChecked { result } => {
                self.medium = match result {
                    Ok(()) => MediumCheck::Passed,
                    Err(_) => MediumCheck::Failed,
                };
                Vec::new()
            }
            Event::LogTargetsRead { run, result } => self.log_targets_read(run, result),
            Event::KeymapRead { keymap, typable } => self.keymap_read(&keymap, typable),
            Event::Step { run, step, news } => self.step_news(run, step, news),
            Event::RecoveryKey { run, key } => self.recovery_key(run, key),
            Event::RolledBack { requester, result } => self.rolled_back(requester, result),
            Event::UnfinishedResolved {
                requester,
                action,
                result,
            } => self.unfinished_resolved(requester, action, result),
            Event::Answered { requester, result } => vec![reply_with(requester, &result)],
            Event::Powered { requester, result } => {
                self.waiting = None;
                vec![reply_with(requester, &result)]
            }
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
            Event::TerminalOpened { requester, run, vt } => {
                self.terminal_opened(requester, run, vt)
            }
            Event::TerminalClosed {
                requester,
                run,
                result,
            } => self.terminal_closed(requester, run, &result),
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

    pub(super) fn repair_occupied(&self) -> bool {
        self.repair.as_ref().is_some_and(Repair::occupied)
    }

    pub(super) fn mars_unlocked(&self) -> bool {
        self.repair
            .as_ref()
            .is_some_and(|repair| repair.unlocked.is_some())
    }

    pub(super) fn disks_in_use(&self) -> Vec<DiskId> {
        let planned = match (&self.work, &self.survey.plan) {
            (Some(work), _) => Some(&work.install.plan.body.disk),
            (None, Some(current)) => Some(&current.plan.body.disk),
            (None, None) => None,
        };
        let unlocked = self
            .repair
            .as_ref()
            .and_then(|repair| repair.unlocked.as_ref())
            .map(|mars| &mars.disk);
        let unfinished = self.unfinished.as_ref().map(|found| &found.disk);
        [planned, unlocked, unfinished]
            .into_iter()
            .flatten()
            .cloned()
            .collect()
    }

    fn power(&mut self, requester: Requester, action: PowerAction) -> Vec<Effect> {
        self.waiting = Some(BusyKind::Power);
        vec![Effect::Start(Job::Power { requester, action })]
    }
}

fn suggest_names(requester: Requester, full_name: &str) -> Vec<Effect> {
    let names = suggested_names(full_name);
    vec![
        Effect::Send {
            to: Audience::One(requester.conn),
            msg: EngineMsg::SuggestedNames {
                id: requester.id,
                username: names.username,
                hostname: names.hostname,
            },
        },
        reply_ok(requester),
    ]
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

fn reply_with(to: Requester, result: &Result<(), StepError>) -> Effect {
    Effect::Reply {
        to,
        refused: result.as_ref().err().map(step_failed),
    }
}
