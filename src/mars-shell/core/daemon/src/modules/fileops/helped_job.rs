use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;

use super::super::files::trash::MountTable;
use super::super::trash::lookup;
use super::job::{Halt, JobId, JobKind, Problem, ProblemCode, Request};
use super::job_child::{ChildNote, JobOrder, PartsOrder, Steer};
use super::mounts;
use super::progress::Progress;
use super::undo::{UndoPlan, Undoable};
use super::work::{End, Note};
use crate::modules::helper_ops;
use crate::util::helper::{Call, Helper, HelperError, Reply, Teller};
use crate::util::jobs::StopFlag;
use crate::util::send_if_listening;
use crate::util::wire_path::StoredPath;

const SILENT_AFTER_CANCEL: Duration = Duration::from_secs(3);
const PARTS_QUIET_LIMIT: Duration = Duration::from_secs(10);

pub(super) struct Started {
    pub helped: Helped,
    pub bridge: JoinHandle<()>,
}

pub(super) struct Helped {
    teller: Teller,
    canceled: Arc<Notify>,
}

impl Helped {
    pub(super) fn steer(&self, steer: &Steer) {
        if let Ok(body) = serde_json::to_value(steer) {
            self.teller.tell(body);
        }
    }

    #[cfg(test)]
    pub(super) fn pid(&self) -> u32 {
        self.teller.helper().pid()
    }

    pub(super) fn cancel(&self, stalled: bool) {
        self.steer(&Steer::Cancel);
        if stalled {
            self.teller.helper().kill();
        } else {
            self.canceled.notify_one();
        }
    }
}

#[must_use]
pub(super) fn wants_helper(request: &Request, undoing: Option<&UndoPlan>) -> bool {
    if !request.kind.can_run_in_a_job_child() {
        return false;
    }
    let table = MountTable::read();
    let mut asked = HashSet::new();
    let every_trash = if request.kind == JobKind::Empty && request.sources.is_empty() {
        lookup::drive_tops(&table)
    } else {
        Vec::new()
    };
    let planned = undoing
        .into_iter()
        .flat_map(|plan| &plan.items)
        .flat_map(|item| {
            let trash = match item {
                Undoable::Trashed(trashed) => Some(trashed.trash.as_path()),
                _ => None,
            };
            [Some(item.shown_path()), Some(item.returns_to()), trash]
                .into_iter()
                .flatten()
        });
    request
        .sources
        .iter()
        .chain(&request.into)
        .chain(&every_trash)
        .map(PathBuf::as_path)
        .chain(planned)
        .filter(|path| asked.insert(*path))
        .any(|path| mounts::stallable_top_in(&table, path).is_some())
}

pub(super) struct Bridge {
    pub id: JobId,
    pub progress: Arc<Progress>,
    pub notes: UnboundedSender<(JobId, Note)>,
    pub stop: StopFlag,
}

pub(super) fn start(
    request: &Request,
    undoing: Option<&UndoPlan>,
    journal: Option<(&Path, f64)>,
    bridge: Bridge,
) -> Result<Started, HelperError> {
    let order = JobOrder {
        id: bridge.id,
        request: Cow::Borrowed(request),
        journal: journal.map(|(folder, started)| (StoredPath::from(folder), started)),
        undoing: undoing.map(Cow::Borrowed),
    };
    let args = serde_json::to_value(order).map_err(|error| HelperError::Spawn(error.into()))?;
    let call = Helper::spawn(helper_ops::program(), Duration::ZERO)?.call("fileops.job", args)?;
    let canceled = Arc::new(Notify::new());
    let helped = Helped {
        teller: call.teller(),
        canceled: Arc::clone(&canceled),
    };
    Ok(Started {
        helped,
        bridge: tokio::spawn(bridged(call, bridge, canceled)),
    })
}

async fn bridged(mut call: Call, bridge: Bridge, canceled: Arc<Notify>) {
    let mut ended = false;
    let mut canceling = false;
    let gone = loop {
        let silent_after_cancel = async {
            if canceling {
                tokio::time::sleep(SILENT_AFTER_CANCEL).await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        let reply = tokio::select! {
            reply = call.next() => reply,
            () = canceled.notified(), if !canceling => {
                canceling = true;
                continue;
            }
            () = silent_after_cancel => {
                call.helper().kill();
                continue;
            }
        };
        match reply {
            Reply::Note(body) => match serde_json::from_value(body) {
                Ok(ChildNote::Progress(mirror)) => bridge.progress.copy_from(mirror),
                Ok(ChildNote::Note(note)) => {
                    ended |= matches!(note, Note::Ended(_));
                    send_if_listening(&bridge.notes, (bridge.id, note));
                }
                Err(_) => {}
            },
            Reply::Done(_) => return,
            Reply::Failed(failure) => break failure.msg,
            Reply::Gone => break "The helper doing it stopped".to_string(),
        }
    };
    if !ended {
        ended_without_answer(&bridge, gone);
    }
}

fn ended_without_answer(bridge: &Bridge, gone: String) {
    let canceled = bridge.stop.is_set();
    let msg = if canceled {
        "Stopped while the place wasn't answering; unfinished pieces stay until it answers again"
            .to_string()
    } else {
        gone
    };
    let problem = Problem {
        path: PathBuf::new(),
        code: ProblemCode::Failed,
        msg,
    };
    send_if_listening(&bridge.notes, (bridge.id, Note::Problem(problem)));
    let end = if canceled {
        End::Halted(Halt::Canceled)
    } else {
        End::Done
    };
    send_if_listening(&bridge.notes, (bridge.id, Note::Ended(end)));
}

pub(super) struct PartsSwept {
    pub problems: Vec<Problem>,
    pub answered: bool,
}

pub(super) async fn remove_parts(job: JobId, folders: Vec<PathBuf>) -> PartsSwept {
    let order = PartsOrder {
        job,
        folders: folders.clone(),
    };
    let answered = match serde_json::to_value(order)
        .map_err(|error| HelperError::Spawn(error.into()))
        .and_then(|args| {
            Helper::spawn(helper_ops::program(), Duration::ZERO)?.call("fileops.remove_parts", args)
        }) {
        Ok(call) => call.answer_within(PARTS_QUIET_LIMIT).await,
        Err(error) => Err(error),
    };
    match answered.map(serde_json::from_value::<Vec<Problem>>) {
        Ok(Ok(problems)) => PartsSwept {
            problems,
            answered: true,
        },
        Ok(Err(error)) => parts_left(folders, &error),
        Err(error) => parts_left(folders, &error),
    }
}

pub(super) async fn swept_safely(
    folders: Vec<PathBuf>,
    sweep: impl Future<Output = PartsSwept> + Send + 'static,
) -> PartsSwept {
    match tokio::spawn(sweep).await {
        Ok(swept) => swept,
        Err(broke) => parts_left(folders, &broke),
    }
}

fn parts_left(folders: Vec<PathBuf>, error: &dyn std::fmt::Display) -> PartsSwept {
    PartsSwept {
        problems: folders
            .into_iter()
            .map(|path| Problem {
                path,
                code: ProblemCode::Failed,
                msg: format!("Unfinished pieces here couldn't be removed: {error}"),
            })
            .collect(),
        answered: false,
    }
}
