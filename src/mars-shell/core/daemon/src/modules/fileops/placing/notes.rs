use std::fmt::Display;
use std::path::Path;

use super::super::super::files::trash::{self, Trashed};
use super::super::job::ProblemCode;
use super::super::work::Work;

pub(super) fn note_not_replaced(work: &Work, path: &Path, why: &impl Display) {
    work.problem(
        path,
        ProblemCode::NotReplaced,
        format!(
            "The file it would replace can't go to the Trash, so both were left as they were: {why}"
        ),
    );
}

pub(super) fn put_back(work: &Work, old: &Trashed, because: &str) {
    let path = old.original.as_path();
    match trash::restored(old) {
        Ok(()) => work.problem(
            path,
            ProblemCode::NotReplaced,
            format!("{because}, so the old file is back under its name"),
        ),
        Err(why) => work.problem(
            path,
            ProblemCode::Failed,
            format!(
                "{because}, and the old file couldn't come back from the Trash ({why}); it is in {} as {}",
                old.trash.display(),
                old.name.display()
            ),
        ),
    }
}

pub(super) fn note_replaced_for_good(work: &Work, path: &Path) {
    work.problem(
        path,
        ProblemCode::ReplacedForGood,
        "This place can't keep the old file, so it was replaced for good".into(),
    );
}
