use std::io;
use std::io::ErrorKind;
use std::path::Path;
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum MediumError {
    #[error("reading {}: {source}", .path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("{} is missing", .path.display())]
    Missing { path: PathBuf },
    #[error("{} is {found} bytes, not {expected}", .path.display())]
    WrongSize {
        path: PathBuf,
        expected: u64,
        found: u64,
    },
    #[error("{} does not match the manifest", .path.display())]
    Damaged { path: PathBuf },
    #[error("the release key is not a minisign public key")]
    BadReleaseKey,
    #[error("the manifest's signature does not check out")]
    BadSignature,
    #[error("the manifest is malformed at line {line}")]
    BadManifest { line: usize },
    #[error("lowering the check's disk priority: {0}")]
    Priority(#[source] io::Error),
    #[error("starting the check: {0}")]
    Resources(#[source] io::Error),
    #[error("the check was cancelled")]
    Cancelled,
}

impl MediumError {
    pub(crate) fn read(path: &Path, source: io::Error) -> Self {
        let path = path.to_owned();
        if source.kind() == ErrorKind::NotFound {
            Self::Missing { path }
        } else {
            Self::Read { path, source }
        }
    }
}
