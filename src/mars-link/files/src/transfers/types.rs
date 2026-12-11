use std::fmt;
use std::fs::File;
use std::io;

use mars_link_proto::PublicKey;
use serde::Deserialize;
use serde::Serialize;

const ID_BITS: u32 = 53;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TransferId(pub u64);

impl TransferId {
    pub(super) fn random() -> Self {
        let mut bytes = [0; 8];
        getrandom::fill(&mut bytes).expect("the system has a random source");
        Self((u64::from_le_bytes(bytes) >> (u64::BITS - ID_BITS)).max(1))
    }
}

impl fmt::Display for TransferId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FileInfo {
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub mime: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdate {
    pub version_code: u64,
    pub sha256: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct ClipboardCopy {
    #[serde(default)]
    pub timestamp: u64,
    #[serde(default)]
    pub connect: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Purpose {
    Files,
    AppUpdate(AppUpdate),
    Clipboard(ClipboardCopy),
}

pub trait Sources: Send + 'static {
    fn open(&mut self, index: usize) -> io::Result<File>;
}

pub trait Sinks: Send + 'static {
    fn create(&mut self, index: usize) -> io::Result<File>;
    fn keep(&mut self, index: usize) -> io::Result<String>;
    fn discard(&mut self, index: usize);
}

pub struct ReadyFiles(Vec<Option<File>>);

impl ReadyFiles {
    #[must_use]
    pub fn new(files: Vec<File>) -> Self {
        Self(files.into_iter().map(Some).collect())
    }

    fn take(&mut self, index: usize) -> io::Result<File> {
        self.0
            .get_mut(index)
            .and_then(Option::take)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
    }
}

impl Sources for ReadyFiles {
    fn open(&mut self, index: usize) -> io::Result<File> {
        self.take(index)
    }
}

impl Sinks for ReadyFiles {
    fn create(&mut self, index: usize) -> io::Result<File> {
        self.take(index)
    }

    fn keep(&mut self, _index: usize) -> io::Result<String> {
        Ok(String::new())
    }

    fn discard(&mut self, _index: usize) {}
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refusal {
    NoSpace { free: u64 },
    Declined,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, thiserror::Error)]
pub enum Failure {
    #[error("the device isn't linked")]
    NotLinked,
    #[error("the device didn't answer")]
    NoAnswer,
    #[error("the link was lost")]
    LinkLost,
    #[error("a file couldn't be read")]
    Read,
    #[error("a file couldn't be saved")]
    Write,
    #[error("the other side couldn't save it")]
    PeerFailed,
    #[error("the other side restarted")]
    Forgotten,
    #[error("the other side sent something wrong")]
    Garbled,
    #[error("mars-link is stopping")]
    Stopping,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Done,
    Canceled { here: bool },
    Refused(Refusal),
    Failed(Failure),
}

#[derive(Clone, Debug)]
pub enum TransferEvent {
    Offered {
        transfer: TransferId,
        peer: PublicKey,
        files: Vec<FileInfo>,
        purpose: Purpose,
    },
    Progress {
        transfer: TransferId,
        done: u64,
        total: u64,
    },
    Saved {
        transfer: TransferId,
        index: usize,
        location: String,
    },
    Ended {
        transfer: TransferId,
        outcome: Outcome,
    },
}
