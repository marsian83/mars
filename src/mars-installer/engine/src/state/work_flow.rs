use std::sync::Arc;

use mars_install_proto::BusyKind;
use mars_install_proto::DiskEffect;
use mars_install_proto::Phase;
use mars_install_proto::RequestRefusal;
use mars_install_proto::Step;
use mars_install_proto::StepStatus;

use super::Effect;
use super::Install;
use super::Job;
use super::Requester;
use super::RunId;
use super::disk_effects;
use super::effect::JobGroup;
use super::effect::StepNews;
use super::failure::failure_of;
use super::failure::step_failed;
use super::finish_step::FinishStep;
use super::install::Keys;
use super::install::Stopped;
use super::install::refuse;
use super::install::reply_ok;
use super::resume::Resume;
use crate::steps::StepError;

const DISK_TRACK: [Step; 3] = [Step::Format, Step::WriteImage, Step::Keys];

impl Install {
    pub(super) fn step_news(&mut self, run: RunId, step: Step, news: StepNews) -> Vec<Effect> {
        let Some(work) = self.work.as_mut().filter(|work| work.run == run) else {
            return Vec::new();
        };
        match news {
            StepNews::Started => {
                work.board
                    .insert(step, StepStatus::Running { progress: None });
                self.step_started(step);
                Vec::new()
            }
            StepNews::Progress(progress) => {
                work.board.insert(
                    step,
                    StepStatus::Running {
                        progress: Some(progress),
                    },
                );
                Vec::new()
            }
            StepNews::Done => {
                work.board.insert(step, StepStatus::Done);
                self.step_done(step)
            }
            StepNews::Failed(error) => {
                work.board.insert(step, StepStatus::Failed);
                work.keys.changing_to = None;
                if step == Step::Keys {
                    self.record_failure(Some(step), error, Resume::Keys);
                    self.phase = Phase::Failed;
                    return Vec::new();
                }
                self.fail(Some(step), error, Resume::after(step));
                vec![Effect::Stop(JobGroup::InstallWork)]
            }
        }
    }

    fn step_started(&mut self, step: Step) {
        let first_write = matches!(step, Step::Shrink | Step::Partition);
        if let Some(work) = &self.work
            && first_write
            && self.disk_effect == DiskEffect::Untouched
        {
            self.disk_effect = DiskEffect::left_unfinished(work.install.install_kind());
        }
        if let Some(phase) = phase_while(step) {
            self.phase = phase;
        }
    }

    fn step_done(&mut self, step: Step) -> Vec<Effect> {
        match step {
            Step::Partition => self.start_disk_track(),
            Step::Format => self.converge_keys(),
            Step::WriteImage => self.start_applying_when_ready(),
            Step::Keys => {
                if let Some(work) = self.work.as_mut() {
                    work.keys.enrolled = work.keys.changing_to.take();
                }
                let mut effects = self.converge_keys();
                effects.extend(self.start_applying_when_ready());
                effects
            }
            Step::Finalize => {
                if let Some(work) = &self.work {
                    self.disk_effect = disk_effects::installed(&work.install);
                }
                self.phase = Phase::Done;
                self.forget_secrets();
                Vec::new()
            }
            Step::Preflight
            | Step::Shrink
            | Step::ApplyAnswers
            | Step::MachinePackages
            | Step::BootSetup
            | Step::Checks
            | Step::FirmwareEntry => Vec::new(),
        }
    }

    fn start_disk_track(&mut self) -> Vec<Effect> {
        let Some(work) = &self.work else {
            return Vec::new();
        };
        self.phase = Phase::Asking;
        vec![Effect::Start(Job::WriteImage {
            run: work.run,
            install: Arc::clone(&work.install),
        })]
    }

    pub(super) fn fail(&mut self, step: Option<Step>, error: StepError, resume: Resume) {
        let run = self.next_run();
        if let Some(work) = self.work.as_mut() {
            work.run = run;
        }
        self.record_failure(step, error, resume);
        self.phase = Phase::Failed;
    }

    pub(super) fn record_failure(&mut self, step: Option<Step>, error: StepError, resume: Resume) {
        self.disk_effect = error.disk_effect.clone();
        self.stopped = Some(Stopped {
            failure: failure_of(step, error, resume),
            resume,
        });
    }

    pub(super) fn retry(&mut self, requester: Requester) -> Vec<Effect> {
        let Some(resume) = self.stopped.as_ref().map(|stopped| stopped.resume) else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        let started = match resume {
            Resume::Scan => {
                self.phase = Phase::Booting;
                Some(self.scan_again().into_iter().collect())
            }
            Resume::DiskTrack => self.restart_disk_track().map(|started| vec![started]),
            Resume::Keys => self.retry_keys(),
            Resume::Finish(from) => self.restart_finish(from).map(|started| vec![started]),
            Resume::Abandon | Resume::Nothing => None,
        };
        let Some(mut effects) = started else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        self.stopped = None;
        effects.push(reply_ok(requester));
        effects
    }

    fn retry_keys(&mut self) -> Option<Vec<Effect>> {
        let work = self.work.as_mut()?;
        work.set_pending([Step::Keys]);
        self.phase = if work.finish_pressed {
            Phase::Writing
        } else {
            Phase::Asking
        };
        let mut effects = self.converge_keys();
        effects.extend(self.start_applying_when_ready());
        Some(effects)
    }

    fn restart_disk_track(&mut self) -> Option<Effect> {
        let run = self.next_run();
        let work = self.work.as_mut()?;
        work.run = run;
        work.set_pending(DISK_TRACK);
        work.keys = Keys::default();
        work.finish_pressed = false;
        self.phase = Phase::Asking;
        Some(Effect::Start(Job::WriteImage {
            run,
            install: Arc::clone(&work.install),
        }))
    }

    fn restart_finish(&mut self, from: FinishStep) -> Option<Effect> {
        let answers = self.answers.final_answers()?;
        let run = self.next_run();
        let work = self.work.as_mut()?;
        work.run = run;
        work.set_pending(from.onward().map(FinishStep::step));
        self.phase = Phase::Applying;
        Some(Effect::Start(Job::Finish {
            run,
            install: Arc::clone(&work.install),
            answers: Arc::new(answers),
            from,
        }))
    }

    pub(super) fn cancel(&mut self, requester: Requester) -> Vec<Effect> {
        let rolls_back = match self.phase {
            Phase::Reviewing => return self.drop_plan(requester),
            Phase::Asking | Phase::Writing => true,
            _ => self
                .stopped
                .as_ref()
                .is_some_and(|stopped| matches!(stopped.resume, Resume::DiskTrack | Resume::Keys)),
        };
        if !rolls_back {
            let mut effects = self.leave_install();
            effects.push(reply_ok(requester));
            return effects;
        }
        let run = self.next_run();
        let Some(work) = self.work.as_mut() else {
            return refuse(requester, RequestRefusal::WrongState);
        };
        work.run = run;
        let job = Job::RollBack {
            requester,
            install: Arc::clone(&work.install),
        };
        self.waiting = Some(BusyKind::Rollback);
        vec![Effect::Stop(JobGroup::InstallWork), Effect::Start(job)]
    }

    pub(super) fn rolled_back(
        &mut self,
        requester: Requester,
        result: Result<DiskEffect, StepError>,
    ) -> Vec<Effect> {
        self.waiting = None;
        match result {
            Ok(effect) => {
                self.disk_effect = effect;
                let mut effects = self.leave_install();
                effects.push(reply_ok(requester));
                effects
            }
            Err(error) => self.failed_on_request(requester, error),
        }
    }

    fn leave_install(&mut self) -> Vec<Effect> {
        self.forget_secrets();
        let left = self.work.take().map(|work| {
            Effect::Start(Job::ForgetInstall {
                install: work.install,
            })
        });
        self.stopped = None;
        self.survey.plan = None;
        self.phase = Phase::Scanning;
        left.into_iter().chain(self.scan_again()).collect()
    }

    pub(super) fn failed_on_request(
        &mut self,
        requester: Requester,
        error: StepError,
    ) -> Vec<Effect> {
        let refusal = step_failed(&error);
        self.fail(None, error, Resume::Nothing);
        refuse(requester, refusal)
    }
}

fn phase_while(step: Step) -> Option<Phase> {
    match step {
        Step::ApplyAnswers | Step::MachinePackages | Step::BootSetup => Some(Phase::Applying),
        Step::Checks => Some(Phase::Checking),
        Step::FirmwareEntry => Some(Phase::FirmwareEntry),
        Step::Finalize => Some(Phase::Finalizing),
        Step::Preflight
        | Step::Shrink
        | Step::Partition
        | Step::Format
        | Step::WriteImage
        | Step::Keys => None,
    }
}
