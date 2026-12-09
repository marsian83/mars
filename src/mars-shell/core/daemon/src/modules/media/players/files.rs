use std::fs;
use std::path::{Path, PathBuf};

use crate::util::py;

#[derive(Clone, Debug)]
pub(crate) struct Files {
    pub choice: PathBuf,
    pub known: PathBuf,
    pub clock: PathBuf,
}

impl Files {
    #[must_use]
    pub(crate) fn in_dir(dir: &Path) -> Files {
        Files {
            choice: dir.join("mars-media-player"),
            known: dir.join("mars-media-tracks.json"),
            clock: dir.join("mars-media-clock.json"),
        }
    }
}

#[must_use]
pub(super) fn read_choice(files: &Files) -> String {
    fs::read_to_string(&files.choice)
        .map(|s| py::strip(&s).to_string())
        .unwrap_or_default()
}

pub(super) fn write_shared_file(path: &Path, contents: &str) {
    if let Err(e) = fs::write(path, contents) {
        log::warn!("media: writing {}: {e}", path.display());
    }
}
