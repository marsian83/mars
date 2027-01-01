use std::path::PathBuf;

use serde_json::json;
use tokio::time::Instant;

use super::super::job::{JobId, JobKind, Request};
use super::super::job_row::Job;
use super::super::undo::{UndoPlan, Undoable};
use super::Serving;
use crate::mailbox::{Cmd, CmdError};
use crate::util::now_s;

impl Serving {
    pub(super) fn start_undo(&mut self, cmd: Cmd) {
        let Cmd { args, reply, .. } = cmd;
        let window = crate::args::optional_text(&args, "window").ok().flatten();
        let plan = self.ctx.acting().and_then(|()| {
            let now = Instant::now();
            let token = match crate::args::optional_text(&args, "undo")? {
                Some(token) => Some(token),
                None => window.and_then(|window| self.undo.latest_of(window, now)),
            };
            let token = token.map(str::to_string);
            token
                .and_then(|token| self.undo.take(&token, window, now))
                .ok_or_else(|| CmdError::not_found("There is nothing to undo".into()))
        });
        match plan {
            Ok(plan) => {
                let id = self.next_id();
                let request = Request {
                    kind: JobKind::Undo,
                    sources: plan
                        .items
                        .iter()
                        .map(|item| item.shown_path().to_path_buf())
                        .collect(),
                    into: plan
                        .items
                        .first()
                        .and_then(|item| item.returns_to().parent())
                        .map(PathBuf::from),
                    window: window.map(str::to_string),
                    on_clash: None,
                    answered: Vec::new(),
                    settled_clashes: Vec::new(),
                    retrying: false,
                    trashed: Vec::new(),
                    permissions: None,
                    edits: Vec::new(),
                    partly_landed: Vec::new(),
                    prints: Vec::new(),
                    renaming: None,
                    reveal: false,
                };
                let mut job = Job::new(id, request, None, now_s());
                job.undoing = Some(plan);
                self.jobs.push(job);
                reply.ok(json!({"job": id.to_string()}));
            }
            Err(error) => reply.err(error),
        }
    }

    pub(super) fn keep_undo(&mut self) {
        let now = Instant::now();
        for job in self.jobs.iter_mut().filter(|job| job.phase.is_over()) {
            if job.undoable.is_empty() {
                continue;
            }
            let undoes = Some(job.request.kind);
            let (forever, items): (Vec<_>, Vec<_>) = std::mem::take(&mut job.undoable)
                .into_iter()
                .partition(Undoable::deletes_for_good);
            let owner = job.request.window.clone();
            let latest = owner.clone().filter(|_| job.request.kind != JobKind::Undo);
            self.undo
                .keep(job.id, latest, UndoPlan { undoes, items }, now);
            let forever = UndoPlan {
                undoes,
                items: forever,
            };
            self.undo.keep(job.id, owner, forever, now);
        }
    }

    pub(super) fn taken_undo(&mut self, id: JobId, window: Option<&str>) -> Vec<Undoable> {
        let now = Instant::now();
        let tokens: Vec<String> = [
            self.undo.token_of(id, now),
            self.undo.forever_of(id, now).map(|(token, _)| token),
        ]
        .into_iter()
        .flatten()
        .map(str::to_owned)
        .collect();
        tokens
            .iter()
            .filter_map(|token| self.undo.take(token, window, now))
            .flat_map(|plan| plan.items.clone())
            .collect()
    }
}
