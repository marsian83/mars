use std::io;
use std::path::Path;

use super::super::files::trash::{self, MountTable, Untrashable};
use super::job::{Halt, JobKind, ProblemCode};
use super::manifest::{Contents, Manifest};
use super::removing::{self, name_text};
use super::undo::{Removal, Undoable};
use super::undoing::changed;
use super::work::Work;
use crate::util::fingerprint::Fingerprint;

#[derive(Clone, Copy)]
pub(super) struct MadeByTheJob<'plan> {
    path: &'plan Path,
    print: Fingerprint,
    contents: &'plan Contents,
}

enum Step {
    Changed,
    Refused(Untrashable),
    Recorded(trash::Recorded),
    Unrecorded(io::Error),
}

impl Step {
    fn recorded(&mut self) -> Option<&mut trash::Recorded> {
        match self {
            Step::Recorded(recorded) => Some(recorded),
            _ => None,
        }
    }
}

impl<'plan> MadeByTheJob<'plan> {
    pub(super) fn in_item(
        item: &'plan Undoable,
        undoes: Option<JobKind>,
    ) -> Option<MadeByTheJob<'plan>> {
        match item {
            Undoable::Placed {
                now_at,
                print,
                contents,
                ..
            } if undoes != Some(JobKind::Move) => Some(MadeByTheJob {
                path: now_at,
                print: *print,
                contents,
            }),
            Undoable::Made {
                path,
                print,
                folder: false,
            } => Some(MadeByTheJob {
                path,
                print: *print,
                contents: &Contents::Unlisted,
            }),
            _ => None,
        }
    }

    fn unchanged(&self) -> bool {
        Fingerprint::read(self.path).is_ok_and(|now| now.unchanged(&self.print))
    }
}

pub(super) struct PutAside<'job> {
    work: &'job Work,
    table: &'job MountTable,
    batch: Vec<(MadeByTheJob<'job>, Step)>,
}

impl<'job> PutAside<'job> {
    pub(super) fn new(work: &'job Work, table: &'job MountTable) -> PutAside<'job> {
        PutAside {
            work,
            table,
            batch: Vec::new(),
        }
    }

    pub(super) fn add(&mut self, made: MadeByTheJob<'job>) -> Result<(), Halt> {
        let step = self.first_step(made);
        self.batch.push((made, step));
        if self.batch.len() < trash::TRASHED_TOGETHER {
            return Ok(());
        }
        self.finish()
    }

    pub(super) fn finish(&mut self) -> Result<(), Halt> {
        trash::made_durable(
            self.batch
                .iter_mut()
                .filter_map(|(_, step)| step.recorded()),
        );
        for (made, step) in self.batch.drain(..) {
            self.work.checkpoint()?;
            self.work.progress.set_current(name_text(made.path));
            settled(self.work, made, step);
            self.work.progress.add_item();
        }
        Ok(())
    }

    fn first_step(&self, made: MadeByTheJob<'_>) -> Step {
        if !made.unchanged() {
            return Step::Changed;
        }
        match self.work.usable_trash_in(self.table, made.path) {
            Err(why) => Step::Refused(why),
            Ok(usable) => trash::recorded(made.path, made.path, &usable)
                .map_or_else(Step::Unrecorded, Step::Recorded),
        }
    }
}

fn settled(work: &Work, made: MadeByTheJob<'_>, step: Step) {
    match step {
        Step::Changed => changed(work, made.path),
        Step::Refused(why) => refused(work, made, &why),
        Step::Recorded(recorded) => {
            if !made.unchanged() {
                return changed(work, made.path);
            }
            if let Err(error) = recorded.moved_in() {
                work.problem(made.path, ProblemCode::Failed, error.to_string());
            }
        }
        Step::Unrecorded(error) => {
            work.problem(made.path, ProblemCode::Failed, error.to_string());
        }
    }
}

fn refused(work: &Work, made: MadeByTheJob<'_>, why: &Untrashable) {
    match (why, Manifest::of_item(made.print, made.contents)) {
        (Untrashable::NoTrashHere(_), None) => {
            work.problem(
                made.path,
                ProblemCode::Unlisted,
                unlisted_reason(why, made.contents),
            );
        }
        (_, manifest) => {
            removing::refused_trash(work, made.path, why, manifest.map(Removal::AsMade));
        }
    }
}

fn unlisted_reason(why: &Untrashable, contents: &Contents) -> String {
    let unknown = match contents {
        Contents::TooMany => "too many items arrived inside it to keep track of",
        Contents::Unlisted | Contents::Listed(_) => "what arrived inside it wasn't recorded",
    };
    format!(
        "It can't go to the Trash: {why}. It stays, because {unknown}, so what was added since can't be told apart"
    )
}
