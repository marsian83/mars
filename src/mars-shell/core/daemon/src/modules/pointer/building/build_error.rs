use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;
use toml_edit::TomlError;

#[derive(Debug, Error)]
pub(in crate::modules::pointer) enum BuildError {
    #[error("{doing} {}: {source}", path.display())]
    Io {
        doing: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    #[error("{} isn't an Xcursor file", path.display())]
    NotXcursor { path: PathBuf },
    #[error("The pointer theme is too large.")]
    TooLarge,
    #[error("This pointer theme contains an invalid shape name or link.")]
    BadShapeName,
    #[error("{} holds no pointer files", folder.display())]
    NoShapes { folder: PathBuf },
    #[error("{} isn't TOML: {source}", path.display())]
    ShapesBroken { path: PathBuf, source: TomlError },
    #[error("{}: [{shape}] has no valid {field}", path.display())]
    ShapeWrong {
        path: PathBuf,
        shape: String,
        field: &'static str,
    },
    #[error("no drawing of {shape} can be used")]
    NoDrawing { shape: String },
    #[error("encoding a picture of {shape}: {source}")]
    Png {
        shape: String,
        source: png::EncodingError,
    },
    #[error("hyprcursor-util didn't start: {source}")]
    HyprcursorNotStarted { source: io::Error },
    #[error("hyprcursor-util failed: {said}")]
    Hyprcursor { said: String },
}

impl BuildError {
    pub(super) fn io(doing: &'static str, path: &Path) -> impl FnOnce(io::Error) -> BuildError {
        let path = path.to_path_buf();
        move |source| BuildError::Io {
            doing,
            path,
            source,
        }
    }
}
