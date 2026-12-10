use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;

use crate::image::ImageError;
use crate::medium::MediumError;

#[derive(Debug, thiserror::Error)]
pub enum SealError {
    #[error("running {tool}: {source}")]
    Tool {
        tool: &'static str,
        source: io::Error,
    },
    #[error("{tool} failed: {status}")]
    ToolFailed {
        tool: &'static str,
        status: ExitStatus,
    },
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("{} is already sealed", .0.display())]
    AlreadySealed(PathBuf),
    #[error("reading {}: {source}", .path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("writing {}: {source}", .path.display())]
    Write { path: PathBuf, source: io::Error },
    #[error("{} is neither a file nor a folder", .0.display())]
    NotAFile(PathBuf),
    #[error("{} cannot be listed: a name is UTF-8, relative and one line", .0.display())]
    UnlistableName(PathBuf),
    #[error("the new signature does not check out with {}: {source}", .public_key.display())]
    SelfCheck {
        public_key: PathBuf,
        source: MediumError,
    },
}
