use std::path::PathBuf;

use serde_json::Value;
use tokio::task::AbortHandle;

use super::super::Done;
use super::note::ArchiveNote;
use crate::util::helper::{Call, Failure, Helper, Reply};

pub(in super::super) enum Step {
    Read {
        format: String,
        entries: Vec<Value>,
        fraction: f64,
        call: Box<Call>,
    },
    Listed(Result<Value, Failure>),
}

pub(crate) struct StopsOnDrop(pub(super) Helper);

impl Drop for StopsOnDrop {
    fn drop(&mut self) {
        self.0.kill();
    }
}

pub(super) struct Reading {
    pub(super) step: AbortHandle,
    pub(super) _reader: Option<StopsOnDrop>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.step.abort();
    }
}

pub(super) fn unreadable(error: &impl ToString) -> Failure {
    Failure {
        code: "unreadable".into(),
        msg: error.to_string(),
    }
}

pub(super) async fn next_step(archive: PathBuf, generation: u64, mut call: Call) -> Done {
    let step = match call.next().await {
        Reply::Note(note) => {
            let note = ArchiveNote::read(note);
            Step::Read {
                format: note.format,
                entries: note.entries,
                fraction: note.fraction,
                call: Box::new(call),
            }
        }
        Reply::Done(done) => Step::Listed(Ok(done)),
        Reply::Failed(failure) => Step::Listed(Err(failure)),
        Reply::Gone => Step::Listed(Err(unreadable(&"The archive reader stopped"))),
    };
    Done::ArchiveStep {
        archive,
        generation,
        step,
    }
}
