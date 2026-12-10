use std::time::Instant;

use mars_install_proto::AnswerKind;
use mars_install_proto::AnswerStatus;
use mars_install_proto::Need;
use mars_install_proto::Phase;

use super::flow::Flow;
use super::pages::Measured;
use super::step::Step;

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is one separate thing the flow compares before and after a message"
)]
pub(super) struct WatchPoints {
    controls: bool,
    unfinished: bool,
    failed: bool,
    repairing: bool,
    before_confirm: bool,
}

const ASKED_IN_ORDER: [(Step, &[Need]); 5] = [
    (
        Step::Keyboard,
        &[Need::Answer {
            kind: AnswerKind::Keyboard,
        }],
    ),
    (
        Step::Account,
        &[
            Need::Answer {
                kind: AnswerKind::User,
            },
            Need::Answer {
                kind: AnswerKind::Hostname,
            },
        ],
    ),
    (
        Step::Passphrase,
        &[Need::Answer {
            kind: AnswerKind::DiskPassphrase,
        }],
    ),
    (Step::Recovery, &[Need::RecoveryKeySaved]),
    (
        Step::Zone,
        &[Need::Answer {
            kind: AnswerKind::Timezone,
        }],
    ),
];

impl Flow {
    #[must_use]
    pub(super) fn watch_points(&self) -> WatchPoints {
        WatchPoints {
            controls: self.engine.controls(),
            unfinished: self.engine.phase() == Some(Phase::Unfinished),
            failed: self.failed(),
            repairing: self.repairing(),
            before_confirm: self.before_confirm(),
        }
    }

    #[must_use]
    pub(super) fn failed(&self) -> bool {
        match self.engine.phase() {
            Some(Phase::Failed) => true,
            Some(Phase::Unfinished | Phase::Repairing) | None => false,
            Some(_) => self.engine.failure().is_some(),
        }
    }

    #[must_use]
    pub(super) fn needs(&self, need: Need) -> bool {
        self.engine
            .state
            .as_ref()
            .is_some_and(|state| state.needs.contains(&need))
    }

    pub(super) fn ask_what_is_missing(&mut self, needs: &[Need]) {
        self.go(first_unanswered(needs));
    }

    #[must_use]
    fn before_confirm(&self) -> bool {
        matches!(
            self.engine.phase(),
            Some(Phase::Booting | Phase::Scanning | Phase::Reviewing)
        )
    }

    #[must_use]
    pub(super) fn repairing(&self) -> bool {
        self.engine.phase() == Some(Phase::Repairing)
    }

    #[must_use]
    pub(super) fn done(&self) -> bool {
        self.engine.phase() == Some(Phase::Done)
    }

    pub(super) fn follow_engine(&mut self, was: &WatchPoints) {
        if !self.engine.controls() || self.engine.state.is_none() {
            return;
        }
        if !self.placed || !was.controls {
            self.place();
            return;
        }
        if self.repairing() || self.step.repairs() {
            self.follow_repair(was.repairing);
            return;
        }
        if self.locked && self.before_confirm() && !was.before_confirm {
            self.place();
            return;
        }
        let unfinished = self.engine.phase() == Some(Phase::Unfinished);
        if unfinished && !was.unfinished {
            self.go(Step::Unfinished);
        } else if !unfinished && was.unfinished && self.step == Step::Unfinished {
            self.leave_unfinished();
        }
        if self.failed() && !was.failed {
            self.forget_secrets();
            self.go(Step::Finish);
        } else if was.failed && !self.failed() {
            self.place();
            return;
        }
        if self.done() && self.done_at.is_none() {
            self.done_at = Some(Instant::now());
            self.engine.recovery_key = None;
            self.forget_secrets();
        }
        if self.step == Step::Disk {
            self.disk_settle();
        }
    }

    fn forget_secrets(&mut self) {
        for step in [
            Step::Account,
            Step::Passphrase,
            Step::Wifi,
            Step::RepairUnlock,
        ] {
            self.forget_secrets_of(step);
        }
    }

    pub(super) fn forget_secrets_of(&mut self, step: Step) {
        match step {
            Step::Account => {
                self.account.password.clear();
                self.account.repeat.clear();
                self.account.repeat_touched = false;
            }
            Step::Passphrase => {
                self.passphrase.value.clear();
                self.passphrase.repeat.clear();
                self.passphrase.checked = Measured::Nothing;
                self.passphrase.warned = false;
            }
            Step::Wifi => self.wifi.password.clear(),
            Step::RepairUnlock => self.repair.secret.clear(),
            _ => {}
        }
    }

    fn follow_repair(&mut self, was_repairing: bool) {
        if !self.repairing() {
            self.leave_repair_steps();
            return;
        }
        if !was_repairing && !self.step.repairs() {
            self.go(self.repair_place());
        }
    }

    pub(super) fn leave_unfinished(&mut self) {
        let to = if self.done() || self.failed() {
            Step::Finish
        } else {
            Step::Hello
        };
        self.step = to;
        self.problem = None;
    }

    fn place(&mut self) {
        self.placed = true;
        let failed = self.failed();
        let Some(state) = &self.engine.state else {
            return;
        };
        let language_given = state.answers.get(&AnswerKind::Language) == Some(&AnswerStatus::Valid);
        let (locked, step) = match state.phase {
            Phase::Unfinished => (false, Step::Unfinished),
            Phase::Booting | Phase::Scanning | Phase::Reviewing if language_given => {
                (false, Step::Disk)
            }
            Phase::Booting | Phase::Scanning | Phase::Reviewing => (false, Step::Hello),
            Phase::Repairing => (false, self.repair_place()),
            Phase::Done | Phase::Failed => (self.engine.plan.is_some(), Step::Finish),
            Phase::Committing
            | Phase::Asking
            | Phase::Writing
            | Phase::Applying
            | Phase::Checking
            | Phase::FirmwareEntry
            | Phase::Finalizing => {
                let step = if state.finish_pressed || failed {
                    Step::Finish
                } else {
                    first_unanswered(&state.needs)
                };
                (true, step)
            }
        };
        if locked && !self.locked {
            self.locked_at = Some(Instant::now());
        }
        self.locked = locked;
        self.step = step;
        self.problem = None;
        self.refill_all();
        if self.step == Step::Disk {
            self.disk_settle();
        }
    }
}

fn first_unanswered(needs: &[Need]) -> Step {
    ASKED_IN_ORDER
        .iter()
        .find(|(_, asked)| asked.iter().any(|need| needs.contains(need)))
        .map_or(Step::Review, |(step, _)| *step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rescued_install_resumes_at_the_first_question_still_open() {
        let needs = [
            Need::Answer {
                kind: AnswerKind::Timezone,
            },
            Need::Answer {
                kind: AnswerKind::Hostname,
            },
        ];
        assert_eq!(first_unanswered(&needs), Step::Account);
        assert_eq!(first_unanswered(&[Need::Finish]), Step::Review);
    }
}
