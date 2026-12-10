use std::time::Duration;

use serde_json::Value;
use tokio::runtime::Handle;

use super::super::files::archive::note::ArchiveNote;
use super::job::Halt;
use super::work::Work;
use crate::modules::helper_ops;
use crate::util::helper::{Call, Failure, Helper, HelperError, Reply};

pub(super) const EXITS_WITH_THE_CALL: Duration = Duration::ZERO;
const LOOK_AT_CANCEL_EVERY: Duration = Duration::from_millis(250);

pub(super) fn called(
    runtime: &Handle,
    op: &str,
    args: Value,
    lingers: Duration,
) -> Result<Call, HelperError> {
    runtime.block_on(async {
        Helper::spawn(helper_ops::program(), lingers).and_then(|helper| helper.call(op, args))
    })
}

pub(super) fn answer_of(
    work: &Work,
    runtime: &Handle,
    mut call: Call,
    mut noted: impl FnMut(ArchiveNote),
) -> Result<Result<Value, Failure>, Halt> {
    loop {
        if let Err(halt) = work.checkpoint() {
            call.helper().kill();
            return Err(halt);
        }
        let reply = runtime
            .block_on(async { tokio::time::timeout(LOOK_AT_CANCEL_EVERY, call.next()).await });
        match reply {
            Err(_) => {}
            Ok(Reply::Note(note)) => noted(ArchiveNote::read(note)),
            Ok(Reply::Done(done)) => return Ok(Ok(done)),
            Ok(Reply::Failed(failure)) => return Ok(Err(failure)),
            Ok(Reply::Gone) => {
                return Ok(Err(Failure {
                    code: "failed".into(),
                    msg: "The archive tool stopped".into(),
                }));
            }
        }
    }
}
