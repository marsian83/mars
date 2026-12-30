use std::path::Path;

use super::super::files::trash::{MountTable, NotMoved, Untrashable};
use super::job::{Halt, JobKind, ProblemCode};
use super::manifest::{Contents, Manifest};
use super::removing::{self, name_text};
use super::trash_batches::{FirstStep, trashed_in_batches};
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

enum Stays {
    Changed,
    Refused(Untrashable),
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
        Fingerprint::read(self.path).is_ok_and(|now| self.is_still(&now))
    }

    fn is_still(&self, now: &Fingerprint) -> bool {
        now.unchanged(&self.print)
    }
}

pub(super) fn put_aside(
    work: &Work,
    table: &MountTable,
    made: &[MadeByTheJob<'_>],
) -> Result<(), Halt> {
    trashed_in_batches(
        work,
        made,
        |made| first_step(work, table, *made),
        |made, step| {
            work.progress.set_current(name_text(made.path));
            settled(work, *made, step);
            work.progress.add_item();
            Ok(())
        },
    )
}

fn first_step(work: &Work, table: &MountTable, made: MadeByTheJob<'_>) -> FirstStep<Stays> {
    if !made.unchanged() {
        return FirstStep::Stays(Stays::Changed);
    }
    match work.usable_trash_in(table, made.path) {
        Err(why) => FirstStep::Stays(Stays::Refused(why)),
        Ok(usable) => FirstStep::recording(made.path, &usable),
    }
}

fn settled(work: &Work, made: MadeByTheJob<'_>, step: FirstStep<Stays>) {
    match step {
        FirstStep::Stays(Stays::Changed) => changed(work, made.path),
        FirstStep::Stays(Stays::Refused(why)) => refused(work, made, &why),
        FirstStep::Recorded(recorded) => {
            match recorded.moved_in_unless(|now| (!made.is_still(now)).then_some(())) {
                Ok(_) => {}
                Err(NotMoved::Failed(error)) if made.unchanged() => {
                    work.problem(made.path, ProblemCode::Failed, error.to_string());
                }
                Err(_) => changed(work, made.path),
            }
        }
        FirstStep::Unrecorded(error) => {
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
