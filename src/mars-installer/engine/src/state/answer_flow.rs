use std::sync::Arc;

use mars_install_proto::Answer;
use mars_install_proto::AnswerProblem;
use mars_install_proto::BusyKind;
use mars_install_proto::EngineMsg;
use mars_install_proto::Phase;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Secret;
use mars_install_proto::Step;

use super::Effect;
use super::Install;
use super::Job;
use super::PassphraseCheck;
use super::Requester;
use super::RunId;
use super::effect::Audience;
use super::effect::KeyChange;
use super::finish_step::FinishStep;
use super::install::Recovery;
use super::install::refuse;
use super::install::reply_ok;
use crate::answers::Recorded;
use crate::answers::TypableSet;
use crate::answers::WifiAsk;

impl Install {
    pub(super) fn answer(&mut self, requester: Requester, answer: Answer) -> Vec<Effect> {
        let mut effects = match self.answers.record(&self.rules, answer) {
            Err(problems) => {
                return refuse(requester, RequestRefusal::AnswerRejected { problems });
            }
            Ok(Recorded::LoadKeymap(keymap)) => vec![Effect::Start(Job::LoadKeymap { keymap })],
            Ok(Recorded::ReadWifi(asked)) => {
                return vec![Effect::Start(Job::ReadWifi { requester, asked })];
            }
            Ok(Recorded::Taken) => self.converge_keys(),
        };
        self.remember_private_words();
        effects.push(reply_ok(requester));
        effects
    }

    pub(super) fn keymap_read(&mut self, keymap: &str, typable: Option<TypableSet>) -> Vec<Effect> {
        self.answers.learn_typable(keymap, typable);
        let mut effects = self.converge_keys();
        effects.extend(self.start_applying_when_ready());
        effects
    }

    pub(super) fn wifi_read(
        &mut self,
        requester: Requester,
        asked: WifiAsk,
        connected: Option<String>,
    ) -> Vec<Effect> {
        match self.answers.learn_wifi(asked, connected) {
            Ok(()) => {
                self.remember_private_words();
                vec![reply_ok(requester)]
            }
            Err(problems) => refuse(requester, RequestRefusal::AnswerRejected { problems }),
        }
    }

    pub(super) fn check_passphrase(
        &self,
        requester: Requester,
        check: &PassphraseCheck,
    ) -> Vec<Effect> {
        let strength = match check {
            PassphraseCheck::Typed(value) => self.answers.passphrase_strength(value.expose()),
            PassphraseCheck::SameAsLogin => match self.answers.login_password_strength() {
                Some(strength) => strength,
                None => {
                    return refuse(
                        requester,
                        RequestRefusal::AnswerRejected {
                            problems: vec![AnswerProblem::UserFirst],
                        },
                    );
                }
            },
        };
        vec![
            Effect::Send {
                to: Audience::One(requester.conn),
                msg: EngineMsg::PassphraseStrength {
                    id: requester.id,
                    strength,
                },
            },
            reply_ok(requester),
        ]
    }

    pub(super) fn recovery_key(&mut self, run: RunId, key: Secret) -> Vec<Effect> {
        let Some(work) = self.work.as_mut().filter(|work| work.run == run) else {
            return Vec::new();
        };
        work.keys.recovery = Recovery::Shown;
        work.keys.unsaved_recovery_key = Some(Secret::new(key.expose().to_owned()));
        vec![Effect::ShowRecoveryKey(key)]
    }

    pub(super) fn recovery_key_saved(&mut self, requester: Requester) -> Vec<Effect> {
        let Some(work) = self.work.as_mut() else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        work.keys.recovery = Recovery::Saved;
        work.keys.unsaved_recovery_key = None;
        vec![reply_ok(requester)]
    }

    pub(super) fn finish(&mut self, requester: Requester) -> Vec<Effect> {
        let needs = self.needs_before_finish();
        if !needs.is_empty() || self.answers.final_answers().is_none() {
            return refuse(requester, RequestRefusal::AnswersMissing { needs });
        }
        let Some(work) = self.work.as_mut() else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        work.finish_pressed = true;
        self.phase = Phase::Writing;
        let mut effects = self.start_applying_when_ready();
        effects.push(reply_ok(requester));
        effects
    }

    pub(super) fn converge_keys(&mut self) -> Vec<Effect> {
        let asking = matches!(self.phase, Phase::Asking | Phase::Writing) && !self.rolling_back();
        let Some(work) = self.work.as_mut() else {
            return Vec::new();
        };
        let formatted = work.has_finished(Step::Format);
        if !asking || !formatted || !work.install.encrypts() || work.keys.busy() {
            return Vec::new();
        }
        let Some(current) = self.answers.valid_passphrase() else {
            return Vec::new();
        };
        let change = match &work.keys.enrolled {
            None => KeyChange::Enrol {
                passphrase: Arc::clone(&current),
            },
            Some(old) if old.expose() == current.expose() => return Vec::new(),
            Some(old) => KeyChange::Replace {
                old: Arc::clone(old),
                new: Arc::clone(&current),
            },
        };
        work.keys.changing_to = Some(current);
        vec![Effect::Start(Job::Keys {
            run: work.run,
            install: Arc::clone(&work.install),
            change,
        })]
    }

    pub(super) fn start_applying_when_ready(&mut self) -> Vec<Effect> {
        let Some(work) = &self.work else {
            return Vec::new();
        };
        let ready = self.phase == Phase::Writing
            && !self.rolling_back()
            && work.finish_pressed
            && work.has_finished(Step::WriteImage)
            && !work.keys.busy();
        if !ready {
            return Vec::new();
        }
        let Some(answers) = self.answers.final_answers() else {
            return Vec::new();
        };
        let job = Job::Finish {
            run: work.run,
            install: Arc::clone(&work.install),
            answers: Arc::new(answers),
            from: FinishStep::ApplyAnswers,
        };
        self.phase = Phase::Applying;
        vec![Effect::Start(job)]
    }

    fn rolling_back(&self) -> bool {
        self.waiting == Some(BusyKind::Rollback)
    }
}
