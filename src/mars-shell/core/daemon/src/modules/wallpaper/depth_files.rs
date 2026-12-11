use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::setting::removed;

pub(super) const ORIGINAL_SUFFIX: &str = "-original";
const MAP_SUFFIX: &str = "-depth.png";
const FACTS_SUFFIX: &str = "-depth.json";
const PART_EXTENSION: &str = "part";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Verdict {
    Ready,
    Flat,
}

#[derive(Debug, Deserialize)]
pub(super) struct DepthFacts {
    pub model: String,
    pub verdict: Verdict,
    pub seconds: f64,
    pub peak_resident_mib: Option<u64>,
}

impl DepthFacts {
    #[must_use]
    fn made_by(&self, model_file: &Path) -> bool {
        model_file
            .file_stem()
            .is_some_and(|name| name.to_string_lossy() == self.model.as_str())
    }
}

#[derive(Debug, Error)]
pub(super) enum FactsError {
    #[error("{0}")]
    Read(#[from] io::Error),
    #[error("{0}")]
    Parse(#[from] serde_json::Error),
    #[error("its map is missing")]
    NoMap,
    #[error("made by {0}")]
    OtherModel(String),
}

#[must_use]
pub(super) fn shipped_map(picture: &Path) -> Option<PathBuf> {
    let name = picture.file_stem()?.to_str()?;
    let map = picture.with_file_name(format!("{name}{MAP_SUFFIX}"));
    map.is_file().then_some(map)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DepthFiles {
    pub map: PathBuf,
    pub facts: PathBuf,
}

impl DepthFiles {
    #[must_use]
    pub(super) fn of(original: &Path, folder: &Path) -> Option<DepthFiles> {
        if original.parent() != Some(folder) {
            return None;
        }
        let stamp = original
            .file_stem()?
            .to_str()?
            .strip_suffix(ORIGINAL_SUFFIX)?;
        Some(DepthFiles {
            map: folder.join(format!("{stamp}{MAP_SUFFIX}")),
            facts: folder.join(format!("{stamp}{FACTS_SUFFIX}")),
        })
    }

    #[must_use]
    pub(super) fn parts(&self, run: u64) -> DepthFiles {
        DepthFiles {
            map: part_of(&self.map, run),
            facts: part_of(&self.facts, run),
        }
    }

    #[must_use]
    pub(super) fn holds(&self, file: &Path) -> bool {
        file == self.map || file == self.facts
    }

    pub(super) fn found(&self, model_file: &Path) -> Result<Option<DepthFacts>, FactsError> {
        let text = match fs::read(&self.facts) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let facts: DepthFacts = serde_json::from_slice(&text)?;
        if !facts.made_by(model_file) {
            return Err(FactsError::OtherModel(facts.model));
        }
        if !self.map.is_file() {
            return Err(FactsError::NoMap);
        }
        Ok(Some(facts))
    }

    pub(super) async fn removed(&self) {
        removed(&self.facts).await;
        removed(&self.map).await;
    }
}

fn part_of(file: &Path, run: u64) -> PathBuf {
    let mut name = OsString::from(file);
    name.push(format!(".{run}.{PART_EXTENSION}"));
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_files_are_named_by_the_original_stamp_and_parts_by_the_run() {
        let files = DepthFiles::of(Path::new("/w/1700-original.jpg"), Path::new("/w")).unwrap();
        assert_eq!(files.map, Path::new("/w/1700-depth.png"));
        assert_eq!(files.facts, Path::new("/w/1700-depth.json"));
        let parts = files.parts(3);
        assert_eq!(parts.map, Path::new("/w/1700-depth.png.3.part"));
        assert_eq!(parts.facts, Path::new("/w/1700-depth.json.3.part"));
        assert_ne!(files.parts(4), parts);
        assert!(files.holds(Path::new("/w/1700-depth.json")));
        assert!(!files.holds(&parts.facts));
    }

    #[test]
    fn only_an_original_in_the_wallpaper_folder_has_depth_files() {
        let folder = Path::new("/w");
        assert_eq!(DepthFiles::of(Path::new("/w/1700.jpg"), folder), None);
        assert_eq!(DepthFiles::of(Path::new("/w/1700-depth.png"), folder), None);
        assert_eq!(
            DepthFiles::of(Path::new("/elsewhere/1700-original.jpg"), folder),
            None
        );
    }
}
