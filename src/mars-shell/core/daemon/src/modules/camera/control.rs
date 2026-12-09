use std::cmp;
use std::future;
use std::io;
use std::io::ErrorKind;
use std::mem;
use std::path::{Path, PathBuf};
use std::time::Duration;

use thiserror::Error;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::time::{self, Instant};

use super::snapshot::{Heard, SnapshotReader};
use crate::util::state_file_watch::StateFileWatch;

const FOLDER: &str = "run/mars-camera";
const SOCKET: &str = "control";
const WATCH: &[u8] = b"watch\n";
const LINE_END: u8 = b'\n';
const SELECT: &str = "select";
const SWITCH_ON: &str = "on";
const SWITCH_OFF: &str = "off";
const OK: &str = "ok";
const OK_SAYING: &str = "ok\t";
const REFUSED: &str = "err\t";
const ANSWER_LIMIT: Duration = Duration::from_secs(2);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(5);

#[derive(Debug, Error)]
pub(super) enum ControlError {
    #[error("the camera service isn't running ({0})")]
    Unreachable(io::Error),
    #[error("the camera service: {0}")]
    Lost(io::Error),
    #[error("the camera service didn't answer in {} s", ANSWER_LIMIT.as_secs())]
    Silent,
    #[error("the camera service closed without an answer")]
    Unanswered,
    #[error("the camera service refused: {0}")]
    Refused(String),
}

struct Watching {
    stream: BufReader<UnixStream>,
    line: Vec<u8>,
    answered: bool,
}

#[derive(Clone, Copy)]
enum Retry {
    Now,
    At(Instant),
    WhenTheSocketAppears,
}

pub(super) struct ControlWatch {
    folder: PathBuf,
    socket: Option<StateFileWatch>,
    watching: Option<Watching>,
    reader: SnapshotReader,
    retry: Retry,
    retry_after: Duration,
}

#[must_use]
pub(super) fn select_request(camera: &str) -> String {
    format!("{SELECT}\t{camera}")
}

#[must_use]
pub(super) fn switch_request(on: bool) -> String {
    let word = if on { SWITCH_ON } else { SWITCH_OFF };
    word.to_string()
}

#[must_use]
pub(super) fn socket_path(root: &Path) -> PathBuf {
    root.join(FOLDER).join(SOCKET)
}

async fn watching(path: &Path) -> io::Result<Watching> {
    let mut stream = UnixStream::connect(path).await?;
    stream.write_all(WATCH).await?;
    Ok(Watching {
        stream: BufReader::new(stream),
        line: Vec::new(),
        answered: false,
    })
}

fn line_taken(line: &mut Vec<u8>) -> String {
    let bytes = mem::take(line);
    let text = String::from_utf8_lossy(&bytes);
    text.strip_suffix('\n').unwrap_or(&text).to_string()
}

impl Watching {
    async fn next_line(&mut self) -> Option<String> {
        let read = self.stream.read_until(LINE_END, &mut self.line).await;
        if !matches!(read, Ok(count) if count > 0) {
            return None;
        }
        Some(line_taken(&mut self.line))
    }
}

fn socket_watch(folder: &Path) -> io::Result<StateFileWatch> {
    StateFileWatch::new(folder.to_path_buf(), SOCKET)
}

async fn socket_changed(socket: &mut Option<StateFileWatch>) {
    let Some(watch) = socket.as_mut() else {
        return future::pending().await;
    };
    if let Err(error) = watch.changed().await {
        log::warn!("camera: watching the camera service's socket: {error}");
        *socket = None;
    }
}

impl ControlWatch {
    #[must_use]
    pub(super) fn new(root: &Path) -> ControlWatch {
        let folder = root.join(FOLDER);
        let socket = socket_watch(&folder)
            .inspect_err(|error| {
                log::warn!(
                    "camera: the camera service's socket isn't watched, only retried: {error}"
                );
            })
            .ok();
        ControlWatch {
            socket,
            folder,
            watching: None,
            reader: SnapshotReader::default(),
            retry: Retry::Now,
            retry_after: FIRST_RETRY,
        }
    }

    pub(super) async fn heard(&mut self) -> Heard {
        loop {
            let Some(watching) = self.watching.as_mut() else {
                self.connected().await;
                continue;
            };
            let line = tokio::select! {
                line = watching.next_line() => line,
                () = socket_changed(&mut self.socket) => continue,
            };
            let Some(line) = line else {
                let answered = watching.answered;
                self.lost();
                if answered {
                    return Heard::Gone;
                }
                continue;
            };
            let Some(heard) = self.reader.heard(&line) else {
                continue;
            };
            if matches!(heard, Heard::Snapshot(_)) {
                watching.answered = true;
                self.retry_after = FIRST_RETRY;
            }
            return heard;
        }
    }

    fn lost(&mut self) {
        self.watching = None;
        self.reader = SnapshotReader::default();
        self.backed_off();
    }

    fn backed_off(&mut self) {
        self.retry = Retry::At(Instant::now() + self.retry_after);
        self.retry_after = cmp::min(self.retry_after * 2, LAST_RETRY);
    }

    async fn waited(&mut self) {
        match self.retry {
            Retry::Now => {}
            Retry::At(at) => {
                tokio::select! {
                    () = socket_changed(&mut self.socket) => {}
                    () = time::sleep_until(at) => {}
                }
            }
            Retry::WhenTheSocketAppears => socket_changed(&mut self.socket).await,
        }
        self.retry = Retry::Now;
    }

    async fn connected(&mut self) {
        if self.socket.is_none() {
            self.socket = socket_watch(&self.folder)
                .inspect_err(|error| log::debug!("camera: watching the socket again: {error}"))
                .ok();
        }
        self.waited().await;
        match watching(&self.folder.join(SOCKET)).await {
            Ok(watching) => self.watching = Some(watching),
            Err(error) if error.kind() == ErrorKind::NotFound && self.socket.is_some() => {
                self.retry = Retry::WhenTheSocketAppears;
            }
            Err(error) => {
                log::debug!("camera: the camera service isn't there yet: {error}");
                self.backed_off();
            }
        }
    }
}

pub(super) async fn asked(socket: &Path, request: &str) -> Result<String, ControlError> {
    time::timeout(ANSWER_LIMIT, answer(socket, request))
        .await
        .map_err(|_| ControlError::Silent)?
}

async fn answer(socket: &Path, request: &str) -> Result<String, ControlError> {
    let mut stream = UnixStream::connect(socket)
        .await
        .map_err(ControlError::Unreachable)?;
    stream
        .write_all(format!("{request}\n").as_bytes())
        .await
        .map_err(ControlError::Lost)?;
    let mut line = Vec::new();
    let read = BufReader::new(stream)
        .read_until(LINE_END, &mut line)
        .await
        .map_err(ControlError::Lost)?;
    if read == 0 {
        return Err(ControlError::Unanswered);
    }
    let reply = line_taken(&mut line);
    if reply == OK {
        return Ok(String::new());
    }
    if let Some(said) = reply.strip_prefix(OK_SAYING) {
        return Ok(said.to_string());
    }
    let why = reply.strip_prefix(REFUSED).unwrap_or(&reply);
    Err(ControlError::Refused(why.to_string()))
}
