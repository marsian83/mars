use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread;

use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;

use super::super::files::archive::unlocked::Unlocked;
use super::super::files::trash::InfoFileRoom;
use super::clash_list;
use super::commands;
use super::helped_job::{self, Bridge, Helped};
use super::job::{Answer, Halt, JobId, Phase, Problem, ProblemCode, ShownPhase};
use super::job_child::Steer;
use super::job_row::Job;
use super::progress::Progress;
use super::work::{Controls, End, Note, Work};
use super::worker;
use crate::mailbox::CmdError;
use crate::util::jobs::{PauseGate, StopOnDrop};
use crate::util::now_s;

pub(super) struct Control {
    pub owner: StopOnDrop,
    pub pause: PauseGate,
    pub answers: Option<Sender<Answer>>,
    pub helper: Option<Helped>,
}

impl Control {
    fn cancel(&mut self, stalled: bool) {
        self.owner.flag().set();
        self.answers = None;
        self.pause.wake();
        if let Some(helper) = &self.helper {
            helper.cancel(stalled);
        }
    }

    fn set_paused(&self, paused: bool) {
        if paused {
            self.pause.pause();
        } else {
            self.pause.resume();
        }
        if let Some(helper) = &self.helper {
            helper.steer(&Steer::Pause(paused));
        }
    }

    #[must_use]
    pub(super) fn answer(&self, answer: Answer) -> bool {
        match (&self.helper, &self.answers) {
            (Some(helper), _) => {
                helper.steer(&Steer::Answer(answer));
                true
            }
            (None, Some(answers)) => answers.send(answer).is_ok(),
            (None, None) => false,
        }
    }
}

pub(super) struct Starting<'a> {
    pub notes: &'a UnboundedSender<(JobId, Note)>,
    pub journal_folder: &'a Path,
    pub unlocked: &'a Unlocked,
    pub info_files: &'a InfoFileRoom,
}

impl Job {
    pub(super) fn start(&mut self, starting: &Starting<'_>) {
        let owner = StopOnDrop::default();
        let pause = PauseGate::default();
        let (answers, answered) = mpsc::channel();
        self.progress = Arc::new(Progress::default());
        self.phase = Phase::Scanning;
        self.waits_for = None;
        let work = Work::new(
            self.id,
            self.request.clone(),
            Arc::clone(&self.progress),
            Controls {
                stop: owner.flag(),
                pause: pause.clone(),
                answers: answered,
                notes: starting.notes.clone(),
            },
        )
        .for_job(
            Some((starting.journal_folder.to_path_buf(), self.started)),
            self.undoing.clone(),
        )
        .with_runtime(tokio::runtime::Handle::current())
        .unlocking_with(starting.unlocked.clone())
        .sharing_info_files(starting.info_files.clone());
        let mut control = Control {
            owner,
            pause,
            answers: Some(answers),
            helper: None,
        };
        let spawned = if helped_job::wants_helper(&self.request, self.undoing.as_deref()) {
            let bridge = Bridge {
                id: self.id,
                progress: Arc::clone(&self.progress),
                notes: starting.notes.clone(),
                stop: control.owner.flag(),
            };
            let journal = Some((starting.journal_folder, self.started));
            helped_job::start(&self.request, self.undoing.as_deref(), journal, bridge)
                .map(|started| {
                    control.owner.owns(started.bridge.abort_handle());
                    control.helper = Some(started.helped);
                })
                .map_err(|error| error.to_string())
        } else {
            thread::Builder::new()
                .name(format!("fileops-{}", self.id))
                .spawn(move || worker::run(&work))
                .map(drop)
                .map_err(|error| error.to_string())
        };
        self.control = Some(control);
        if let Err(error) = spawned {
            self.problems.push(Problem {
                path: self.request.sources.first().cloned().unwrap_or_default(),
                code: ProblemCode::Failed,
                msg: format!("Couldn't start: {error}"),
            });
            self.end(End::Done);
        }
    }

    pub(super) fn enter(&mut self, phase: Phase) {
        self.scanned |= matches!(phase, Phase::Running | Phase::Flushing);
        self.phase = phase;
        self.refresh(Instant::now().into_std());
    }

    pub(super) fn ask(&mut self, clashes: usize, msg: String, rows: Vec<Value>) {
        self.scanned = true;
        self.clashes = clashes;
        self.clash_msg = msg;
        self.clash_rows = rows;
        self.phase = Phase::Asking;
        self.refresh(Instant::now().into_std());
    }

    pub(super) fn end(&mut self, end: End) {
        let now = Instant::now().into_std();
        self.refresh(now);
        self.phase = match end {
            End::Done => Phase::Done,
            End::Halted(Halt::Canceled) => Phase::Canceled,
            End::Halted(Halt::Told) => Phase::Failed,
            End::Halted(halt) => {
                let (code, msg) = match halt {
                    Halt::NoSpace => (ProblemCode::NoSpace, "The drive is full"),
                    _ => (ProblemCode::ReadOnly, "The drive became read-only"),
                };
                self.problems.push(Problem {
                    path: self.request.into.clone().unwrap_or_default(),
                    code,
                    msg: msg.into(),
                });
                Phase::Failed
            }
        };
        self.paused = false;
        self.clash_rows = Vec::new();
        self.control = None;
        self.ended = Some(now_s());
        self.ended_at = Some(now);
    }

    pub(super) fn pause(&mut self) {
        if let Some(control) = &self.control {
            control.set_paused(true);
            self.paused = true;
        }
    }

    pub(super) fn resume(&mut self) {
        if let Some(control) = &self.control {
            control.set_paused(false);
            self.paused = false;
            self.rate = None;
        }
    }

    pub(super) fn cancel(&mut self) {
        let stalled = self.shown_phase(Instant::now().into_std()) == ShownPhase::Stalled;
        match &mut self.control {
            Some(control) => control.cancel(stalled),
            None if self.phase == Phase::Queued => self.end(End::Halted(Halt::Canceled)),
            None => {}
        }
    }

    pub(super) fn answer_clashes(&mut self, args: &Value) -> Result<(), CmdError> {
        let answer = match args.get("each") {
            Some(each) => Answer::Each(clash_list::ticks(each, self.clashes)?),
            None => Answer::All(commands::clash_answer(
                crate::args::text(args, "all")?,
                "all",
            )?),
        };
        let control = self
            .control
            .as_ref()
            .filter(|_| self.phase == Phase::Asking)
            .ok_or_else(|| CmdError::bad_request(format!("job {} isn't asking", self.id)))?;
        if !control.answer(answer) {
            return Err(CmdError::bad_request(format!("job {} has ended", self.id)));
        }
        self.phase = Phase::Running;
        self.clash_rows = Vec::new();
        Ok(())
    }
}
