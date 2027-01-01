use serde_json::json;
use tokio::time::Instant;

use super::super::commands;
use super::super::job::{ClashAnswer, JobId, JobKind, Phase, Request, Settled};
use super::super::job_row::Job;
use super::super::journal::CutOff;
use super::Serving;
use crate::mailbox::{Cmd, CmdError, Reply};
use crate::util::now_s;

impl Serving {
    pub(super) fn interrupted(&mut self, cut_off: Vec<CutOff>) {
        let now = Instant::now().into_std();
        for cut in cut_off {
            self.last_id = self.last_id.max(cut.id.0);
            let Ok(kind) = cut.kind.parse::<JobKind>() else {
                continue;
            };
            let request = Request {
                kind,
                sources: cut.sources,
                into: cut.into,
                window: cut.window,
                on_clash: cut.on_clash,
                answered: cut.answered,
                settled_clashes: cut.settled_clashes,
                retrying: false,
                trashed: Vec::new(),
                permissions: None,
                edits: Vec::new(),
                partly_landed: cut.partly_landed,
                prints: cut.prints,
                renaming: None,
                reveal: false,
            };
            let mut job = Job::new(cut.id, request, None, cut.started);
            job.settled = cut
                .finished
                .into_iter()
                .map(|source| {
                    let settled = Settled {
                        source: source.clone(),
                        troubled: false,
                        landed: None,
                    };
                    (source, settled)
                })
                .collect();
            job.unswept = cut.parts_on_mounts;
            job.phase = Phase::Interrupted;
            job.problems = cut.problems;
            job.ended = Some(now_s());
            job.ended_at = Some(now);
            self.jobs.push(job);
        }
    }

    pub(super) fn continue_job(&mut self, cmd: Cmd) {
        let Cmd { args, reply, .. } = cmd;
        let found = self.ctx.acting().and_then(|()| {
            let id = commands::job_id(&args)?;
            let at = self
                .jobs
                .iter()
                .position(|job| job.id == id && job.phase == Phase::Interrupted)
                .ok_or_else(|| CmdError::not_found(format!("no interrupted job {id}")))?;
            continuable(&self.jobs[at]).map(|()| at)
        });
        match found {
            Ok(at) => self.continue_cut_off(at, reply),
            Err(error) => reply.err(error),
        }
    }

    pub(super) fn retry_job(&mut self, cmd: Cmd) {
        let Cmd { args, reply, .. } = cmd;
        let found = self.ctx.acting().and_then(|()| {
            let id = commands::job_id(&args)?;
            let at = self
                .jobs
                .iter()
                .position(|job| job.id == id)
                .ok_or_else(|| CmdError::not_found(format!("no job {id}")))?;
            retryable(&self.jobs[at]).map(|()| at)
        });
        match found {
            Ok(at) if self.jobs[at].undoing.is_some() => {
                self.undo_again(at);
                reply.ok(json!({}));
            }
            Ok(at) => self.continue_cut_off(at, reply),
            Err(error) => reply.err(error),
        }
    }

    fn undo_again(&mut self, at: usize) {
        let id = self.jobs[at].id;
        self.withdraw_end_note(id);
        let window = self.jobs[at].request.window.clone();
        let undoable = self.taken_undo(id, window.as_deref());
        let job = &mut self.jobs[at];
        job.undoable = undoable;
        job.problems.clear();
        job.left_in_both.clear();
        job.request.retrying = true;
        job.request.on_clash = Some(ClashAnswer::Skip);
        job.phase = Phase::Queued;
        job.scanned = false;
        job.rate = None;
        job.ended = None;
        job.ended_at = None;
    }

    fn continue_cut_off(&mut self, at: usize, reply: Reply) {
        let job = &self.jobs[at];
        if !self.readmitting.insert(job.id) {
            return reply.err(being_readmitted(job.id));
        }
        let request = job.rerun();
        self.check(request, reply, Some(job.id));
    }
}

fn continuable(job: &Job) -> Result<(), CmdError> {
    let id = job.id;
    if !job.request.kind.continues_after_a_restart() {
        return Err(CmdError::bad_request(format!(
            "job {id} can't be continued after a restart"
        )));
    }
    if job.sweeping() {
        return Err(still_sweeping());
    }
    if !job.can_continue() {
        return Err(CmdError::bad_request(format!(
            "job {id} has nothing left to continue"
        )));
    }
    Ok(())
}

fn retryable(job: &Job) -> Result<(), CmdError> {
    if job.phase == Phase::Interrupted {
        return Err(CmdError::bad_request(format!(
            "job {} was cut off by a restart; use fileops.continue",
            job.id
        )));
    }
    if job.can_retry() {
        return Ok(());
    }
    Err(CmdError::bad_request(format!(
        "job {} has nothing to retry",
        job.id
    )))
}

pub(super) fn still_sweeping() -> CmdError {
    CmdError::bad_request(
        "Its unfinished pieces are still being removed; try again in a moment".into(),
    )
}

pub(super) fn being_readmitted(id: JobId) -> CmdError {
    CmdError::bad_request(format!("job {id} is being checked to start again"))
}
