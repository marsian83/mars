use std::collections::BTreeSet;
use std::time::Duration;
use std::time::Instant;

use anyhow::Context;
use mars_install_proto::Answer;
use mars_install_proto::AnswerKind;
use mars_install_proto::AnswerStatus;
use mars_install_proto::Failure;
use mars_install_proto::InstallState;
use mars_install_proto::MediumCheck;
use mars_install_proto::Need;
use mars_install_proto::Phase;
use mars_install_proto::Request;
use mars_install_proto::Step;
use mars_install_proto::StepStatus;
use mars_install_proto::TypedWord;
use serde_json::Value;

use super::session::EngineSession;

const TICK: Duration = Duration::from_millis(500);

pub(crate) enum Stop {
    Done,
    Failed(Failure),
    Halted,
}

pub(crate) struct Autopilot<'case> {
    answers: &'case [Value],
    bitlocker_tick: bool,
    confirmed: BTreeSet<u64>,
    answered: BTreeSet<AnswerKind>,
    key_saved: bool,
    finished: bool,
}

impl<'case> Autopilot<'case> {
    pub(crate) fn new(answers: &'case [Value], bitlocker_tick: bool) -> Self {
        Self {
            answers,
            bitlocker_tick,
            confirmed: BTreeSet::new(),
            answered: BTreeSet::new(),
            key_saved: false,
            finished: false,
        }
    }

    pub(crate) fn drive(
        &mut self,
        session: &mut EngineSession,
        limit: Duration,
        halt: &mut dyn FnMut(&EngineSession) -> anyhow::Result<bool>,
    ) -> anyhow::Result<Stop> {
        let deadline = Instant::now() + limit;
        loop {
            if halt(session)? {
                return Ok(Stop::Halted);
            }
            let state = session.install_state()?;
            match state.phase {
                Phase::Done => return Ok(Stop::Done),
                Phase::Failed => {
                    return state
                        .failure
                        .map(Stop::Failed)
                        .context("the install failed without an error message");
                }
                _ => self.act(session, &state)?,
            }
            let now = Instant::now();
            if now >= deadline {
                anyhow::bail!(
                    "the install didn't end within {limit:?} (phase {:?}, running {:?}, medium {:?})",
                    state.phase,
                    running_steps(&state),
                    state.medium
                );
            }
            session.pump((now + TICK).min(deadline))?;
        }
    }

    fn act(&mut self, session: &mut EngineSession, state: &InstallState) -> anyhow::Result<()> {
        if state.phase == Phase::Reviewing && state.medium != MediumCheck::Checking {
            self.confirm(session)?;
        }
        let mut waiting = false;
        for need in &state.needs {
            match *need {
                Need::Answer { kind } => {
                    self.answer(session, state, kind)?;
                    waiting = true;
                }
                Need::RecoveryKeySaved => {
                    if session.recovery_key_shown && !self.key_saved {
                        session.expect_taken(Request::RecoveryKeySaved, "recovery_key_saved")?;
                        self.key_saved = true;
                    }
                    waiting = true;
                }
                Need::Finish => {
                    if !waiting && !self.finished {
                        session.expect_taken(Request::Finish, "finish")?;
                        self.finished = true;
                    }
                }
            }
        }
        Ok(())
    }

    fn confirm(&mut self, session: &mut EngineSession) -> anyhow::Result<()> {
        let Some(offered) = &session.plan else {
            return Ok(());
        };
        if self.confirmed.contains(&offered.id) {
            return Ok(());
        }
        let id = offered.id;
        let confirm = Request::Confirm {
            plan_id: id,
            plan_digest: offered.plan.digest.clone(),
            typed: offered
                .plan
                .body
                .typed_word
                .map_or("", TypedWord::word)
                .to_owned(),
            bitlocker_key_ack: self.bitlocker_tick && offered.bitlocker_ack.is_some(),
        };
        session.expect_taken(confirm, "confirm")?;
        self.confirmed.insert(id);
        Ok(())
    }

    fn answer(
        &mut self,
        session: &mut EngineSession,
        state: &InstallState,
        kind: AnswerKind,
    ) -> anyhow::Result<()> {
        if let Some(AnswerStatus::Invalid { problems }) = state.answers.get(&kind) {
            anyhow::bail!("the engine finds the case's {kind:?} answer wrong: {problems:?}");
        }
        if self.answered.contains(&kind) {
            return Ok(());
        }
        let name = serde_json::to_value(kind)?;
        let value = self
            .answers
            .iter()
            .find(|answer| answer["kind"] == name)
            .with_context(|| {
                format!("the engine asks for {name}, which the case doesn't answer")
            })?;
        let answer: Answer = serde_json::from_value(value.clone())
            .with_context(|| format!("the case's {name} answer isn't one the protocol knows"))?;
        session.expect_taken(Request::Answer { answer }, &format!("the {name} answer"))?;
        self.answered.insert(kind);
        Ok(())
    }
}

fn running_steps(state: &InstallState) -> Vec<Step> {
    state
        .steps
        .iter()
        .filter(|(_, status)| matches!(status, StepStatus::Running { .. }))
        .map(|(step, _)| *step)
        .collect()
}
