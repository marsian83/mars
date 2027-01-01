use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use rustix::io::Errno;
use serde::{Deserialize, Serialize};

use super::super::files::renaming::PlannedRename;
use super::super::props::request::Request as PermissionsRequest;
use super::answered::AnsweredScan;
use super::archive_edits::Edit;
use super::trashed::TrashedItem;
use super::walking::Folder;
use crate::util::fingerprint::Fingerprint;
use crate::util::wire_name::named_on_the_wire;
use crate::util::wire_path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct JobId(pub u64);

impl fmt::Display for JobId {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}", self.0)
    }
}

impl FromStr for JobId {
    type Err = std::num::ParseIntError;

    fn from_str(text: &str) -> Result<JobId, Self::Err> {
        text.parse().map(JobId)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum JobKind {
    Copy,
    Move,
    Duplicate,
    Link,
    Trash,
    Delete,
    Undo,
    Restore,
    Purge,
    Empty,
    Permissions,
    Extract,
    ArchiveEdit,
    Rename,
    Compress,
}

impl JobKind {
    #[must_use]
    pub(super) fn reaches_into_trashes(self) -> bool {
        matches!(
            self,
            JobKind::Restore | JobKind::Purge | JobKind::Empty | JobKind::Undo
        )
    }

    #[must_use]
    pub(super) fn continues_after_a_restart(self) -> bool {
        matches!(
            self,
            JobKind::Copy
                | JobKind::Move
                | JobKind::Duplicate
                | JobKind::Link
                | JobKind::Trash
                | JobKind::Delete
                | JobKind::Extract
        )
    }

    #[must_use]
    pub(super) fn removes_only_the_chosen_items(self) -> bool {
        matches!(self, JobKind::Trash | JobKind::Delete)
    }

    #[must_use]
    pub(super) fn can_run_in_a_job_child(self) -> bool {
        match self {
            JobKind::Extract | JobKind::ArchiveEdit | JobKind::Compress => false,
            JobKind::Rename
            | JobKind::Copy
            | JobKind::Move
            | JobKind::Duplicate
            | JobKind::Link
            | JobKind::Trash
            | JobKind::Delete
            | JobKind::Undo
            | JobKind::Restore
            | JobKind::Purge
            | JobKind::Empty
            | JobKind::Permissions => true,
        }
    }

    #[must_use]
    pub(super) fn reruns_after_a_failure(self) -> bool {
        self != JobKind::Rename
    }

    #[must_use]
    pub(super) fn works_in_a_trash(self) -> bool {
        matches!(self, JobKind::Restore | JobKind::Purge | JobKind::Empty)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Queued,
    Scanning,
    Running,
    Asking,
    Flushing,
    Done,
    Failed,
    Canceled,
    Interrupted,
}

impl Phase {
    #[must_use]
    pub(super) fn is_over(self) -> bool {
        matches!(
            self,
            Phase::Done | Phase::Failed | Phase::Canceled | Phase::Interrupted
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ShownPhase {
    Queued,
    Scanning,
    Running,
    Paused,
    Asking,
    Stalled,
    Flushing,
    Done,
    Failed,
    Canceled,
    Interrupted,
}

impl From<Phase> for ShownPhase {
    fn from(phase: Phase) -> ShownPhase {
        match phase {
            Phase::Queued => ShownPhase::Queued,
            Phase::Scanning => ShownPhase::Scanning,
            Phase::Running => ShownPhase::Running,
            Phase::Asking => ShownPhase::Asking,
            Phase::Flushing => ShownPhase::Flushing,
            Phase::Done => ShownPhase::Done,
            Phase::Failed => ShownPhase::Failed,
            Phase::Canceled => ShownPhase::Canceled,
            Phase::Interrupted => ShownPhase::Interrupted,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ClashAnswer {
    Replace,
    KeepBoth,
    Skip,
}

named_on_the_wire!(JobKind, Phase, ShownPhase, ClashAnswer, ProblemCode);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Answer {
    All(ClashAnswer),
    Each(Vec<ClashAnswer>),
    Password(Option<String>),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Request {
    pub kind: JobKind,
    #[serde(with = "wire_path::many")]
    pub sources: Vec<PathBuf>,
    #[serde(with = "wire_path::maybe")]
    pub into: Option<PathBuf>,
    pub window: Option<String>,
    pub on_clash: Option<ClashAnswer>,
    pub answered: Vec<AnsweredScan>,
    pub settled_clashes: Vec<SettledClash>,
    pub retrying: bool,
    pub trashed: Vec<TrashedItem>,
    pub permissions: Option<PermissionsRequest>,
    pub edits: Vec<Edit>,
    pub partly_landed: Vec<Settled>,
    pub prints: Vec<SourcePrint>,
    pub renaming: Option<Vec<PlannedRename>>,
    #[serde(default)]
    pub reveal: bool,
}

impl Request {
    pub(super) fn print_the_chosen_items(&mut self) {
        if !self.kind.removes_only_the_chosen_items() {
            return;
        }
        self.prints = self
            .sources
            .iter()
            .filter_map(|source| {
                let (folder, name) = Folder::holding(source).ok()?;
                let print = Fingerprint::read_at(&folder, &name).ok()?;
                Some(SourcePrint {
                    source: source.clone(),
                    print,
                })
            })
            .collect();
    }

    #[must_use]
    pub(super) fn landed_as(&self, source: &Path) -> Option<&LandedAs> {
        self.partly_landed
            .iter()
            .find(|settled| settled.source == source)
            .and_then(|settled| settled.landed.as_ref())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Settled {
    #[serde(with = "wire_path::one")]
    pub source: PathBuf,
    pub troubled: bool,
    pub landed: Option<LandedAs>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct SourcePrint {
    #[serde(with = "wire_path::one")]
    pub source: PathBuf,
    pub print: Fingerprint,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct LandedAs {
    #[serde(with = "wire_path::one")]
    pub path: PathBuf,
    pub print: Fingerprint,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct SettledClash {
    #[serde(with = "wire_path::one")]
    pub source: PathBuf,
    pub landed: LandedAs,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Problem {
    #[serde(with = "wire_path::one")]
    pub path: PathBuf,
    pub code: ProblemCode,
    pub msg: String,
}

impl Problem {
    #[must_use]
    pub(super) fn is_a_failure(&self) -> bool {
        !matches!(
            self.code,
            ProblemCode::KeptBoth | ProblemCode::Metadata | ProblemCode::ReplacedForGood
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ProblemCode {
    Bomb,
    Changed,
    CutOff,
    Denied,
    Encrypted,
    Exists,
    Failed,
    Gone,
    KeptBoth,
    LeftInBoth,
    Linked,
    Metadata,
    Missing,
    NoOriginal,
    NoSpace,
    NoTrash,
    NoTrashHere,
    NotReplaced,
    ReadOnly,
    Refused,
    ReplacedForGood,
    Special,
    TooBig,
    Unavailable,
    Unlisted,
    Unreadable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Halt {
    Canceled,
    NoSpace,
    ReadOnly,
    Told,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum ItemError {
    Halt(Halt),
    Problem { code: ProblemCode, error: Errno },
}

impl From<Halt> for ItemError {
    fn from(halt: Halt) -> ItemError {
        ItemError::Halt(halt)
    }
}

impl From<Errno> for ItemError {
    fn from(error: Errno) -> ItemError {
        match error {
            Errno::NOSPC | Errno::DQUOT => ItemError::Halt(Halt::NoSpace),
            Errno::ROFS => ItemError::Halt(Halt::ReadOnly),
            _ => ItemError::Problem {
                code: problem_code_of(error),
                error,
            },
        }
    }
}

#[must_use]
pub(super) fn problem_code_of(error: Errno) -> ProblemCode {
    match error {
        Errno::ACCESS | Errno::PERM => ProblemCode::Denied,
        Errno::FBIG => ProblemCode::TooBig,
        Errno::NOENT => ProblemCode::Gone,
        _ => ProblemCode::Failed,
    }
}

impl From<std::io::Error> for ItemError {
    fn from(error: std::io::Error) -> ItemError {
        ItemError::from(Errno::from_io_error(&error).unwrap_or(Errno::IO))
    }
}
