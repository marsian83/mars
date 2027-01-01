use std::future;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use tokio::sync::{Mutex, OwnedMutexGuard};
use tokio::task::{self, JoinHandle};

use crate::mailbox::{CmdError, Reply};
use crate::util::disk_space::is_disk_full;

type Write = Box<dyn FnOnce(&Path) -> io::Result<()> + Send>;
type Turn = OwnedMutexGuard<()>;

#[derive(Clone, Default)]
pub(super) struct Disk(Arc<Mutex<()>>);

struct Job {
    file: PathBuf,
    write: Write,
    answers: Vec<(Reply, Value)>,
}

struct Running {
    file: PathBuf,
    answers: Vec<(Reply, Value)>,
    written: JoinHandle<(Turn, io::Result<()>)>,
}

pub(super) struct Writer {
    disk: Disk,
    turn: Option<Turn>,
    waiting: Vec<Job>,
    running: Option<Running>,
}

impl Writer {
    pub(super) async fn after_the_last_one(disk: Disk) -> Writer {
        let turn = Arc::clone(&disk.0).lock_owned().await;
        Writer {
            disk,
            turn: Some(turn),
            waiting: Vec::new(),
            running: None,
        }
    }

    pub(super) fn write(
        &mut self,
        file: PathBuf,
        write: impl FnOnce(&Path) -> io::Result<()> + Send + 'static,
    ) {
        let answers = match self.waiting.iter().position(|job| job.file == file) {
            Some(older) => self.waiting.remove(older).answers,
            None => Vec::new(),
        };
        self.waiting.push(Job {
            file,
            write: Box::new(write),
            answers,
        });
        self.start_next();
    }

    pub(super) fn answer_once_written(&mut self, file: &Path, reply: Reply, answer: Value) {
        let waiting = self.waiting.iter_mut().find(|job| job.file == file);
        let running = self.running.as_mut().filter(|job| job.file == file);
        match (waiting, running) {
            (Some(job), _) => job.answers.push((reply, answer)),
            (None, Some(job)) => job.answers.push((reply, answer)),
            (None, None) => reply.ok(answer),
        }
    }

    pub(super) async fn one_is_written(&mut self) {
        let Some(running) = &mut self.running else {
            return future::pending().await;
        };
        let ended = (&mut running.written).await;
        let Some(Running { file, answers, .. }) = self.running.take() else {
            return;
        };
        let written = match ended {
            Ok((turn, written)) => {
                self.turn = Some(turn);
                written
            }
            Err(error) => {
                self.turn = Arc::clone(&self.disk.0).try_lock_owned().ok();
                Err(error.into())
            }
        };
        if let Err(error) = &written {
            log::warn!("notify: writing {}: {error}", file.display());
        }
        for (reply, answer) in answers {
            reply.send(match &written {
                Ok(()) => Ok(answer),
                Err(error) => Err(not_saved(error)),
            });
        }
        self.start_next();
    }

    fn start_next(&mut self) {
        if self.waiting.is_empty() {
            return;
        }
        let Some(turn) = self.turn.take() else {
            return;
        };
        let Job {
            file,
            write,
            answers,
        } = self.waiting.remove(0);
        let to = file.clone();
        self.running = Some(Running {
            file,
            answers,
            written: task::spawn_blocking(move || {
                let written = write(&to);
                (turn, written)
            }),
        });
    }
}

fn not_saved(error: &io::Error) -> CmdError {
    let why = match error.kind() {
        _ if is_disk_full(error) => "The disk is full".into(),
        io::ErrorKind::ReadOnlyFilesystem => "The disk can't be written to".into(),
        _ => format!("It couldn't be saved ({error})"),
    };
    CmdError::new("failed", format!("{why}, so this lasts until you restart."))
}

#[cfg(test)]
mod tests;
