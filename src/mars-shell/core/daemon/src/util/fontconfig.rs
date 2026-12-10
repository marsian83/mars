use std::io;
use std::num::ParseIntError;
use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::str::FromStr;

use thiserror::Error;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

const SFNT_MAGICS: [[u8; 4]; 3] = [[0x00, 0x01, 0x00, 0x00], *b"OTTO", *b"true"];
const FC_SCAN: &str = "fc-scan";
const FC_CACHE: &str = "fc-cache";
const FC_MATCH: &str = "fc-match";
const RESCAN_EVEN_IF_CACHED: &str = "--force";
const FIRST_FAMILY_PER_FACE: &str = "%{family[0]}\n";
const LANGUAGES_FILE_AND_INDEX: &str = "%{lang}\n%{file}\n%{index}";
const LANGUAGE_SEPARATOR: char = '|';
const INDEX_IN_FILE_BITS: u32 = 0xffff;

#[derive(Debug, Error)]
pub enum CacheError {
    #[error("fc-cache: {0}")]
    NotStarted(io::Error),
    #[error("fc-cache {}: {said}", folder.display())]
    Failed { folder: PathBuf, said: String },
}

#[derive(Debug, Error)]
pub enum ResolveError {
    #[error("fc-match: {0}")]
    NotStarted(io::Error),
    #[error("fc-match {family}: {said}")]
    Failed { family: String, said: String },
    #[error("fc-match {family}: {source}")]
    Unreadable {
        family: String,
        source: ParseFaceError,
    },
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ParseFaceError {
    #[error("expected the languages, the file and the index on lines of their own")]
    MissingLines,
    #[error("index {index:?}: {source}")]
    Index {
        index: String,
        source: ParseIntError,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub struct ResolvedFace {
    languages: Vec<String>,
    pub file: PathBuf,
    pub index_in_file: u32,
}

impl ResolvedFace {
    #[must_use]
    pub fn has_language(&self, tag: &str) -> bool {
        self.languages.iter().any(|language| language == tag)
    }
}

impl FromStr for ResolvedFace {
    type Err = ParseFaceError;

    fn from_str(printed: &str) -> Result<ResolvedFace, ParseFaceError> {
        let mut lines = printed.splitn(3, '\n');
        let (Some(languages), Some(file), Some(index)) = (lines.next(), lines.next(), lines.next())
        else {
            return Err(ParseFaceError::MissingLines);
        };
        let index = index.trim();
        let fontconfig_index: u32 = index.parse().map_err(|source| ParseFaceError::Index {
            index: index.to_string(),
            source,
        })?;
        Ok(ResolvedFace {
            languages: languages
                .split(LANGUAGE_SEPARATOR)
                .map(str::trim)
                .filter(|language| !language.is_empty())
                .map(String::from)
                .collect(),
            file: PathBuf::from(file),
            index_in_file: fontconfig_index & INDEX_IN_FILE_BITS,
        })
    }
}

async fn has_sfnt_header(file: &Path) -> bool {
    let mut header = [0_u8; 4];
    let Ok(mut opened) = tokio::fs::File::open(file).await else {
        return false;
    };
    opened.read_exact(&mut header).await.is_ok() && SFNT_MAGICS.contains(&header)
}

pub async fn font_family(file: &Path) -> Option<String> {
    if !has_sfnt_header(file).await {
        return None;
    }
    let scanned = Command::new(FC_SCAN)
        .arg("--format")
        .arg(FIRST_FAMILY_PER_FACE)
        .arg(file)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .ok()?;
    if !scanned.status.success() {
        return None;
    }
    String::from_utf8_lossy(&scanned.stdout)
        .lines()
        .map(str::trim)
        .find(|family| !family.is_empty())
        .map(String::from)
}

pub async fn cache_refreshed(folder: &Path) -> Result<(), CacheError> {
    let refreshed = Command::new(FC_CACHE)
        .arg(RESCAN_EVEN_IF_CACHED)
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(CacheError::NotStarted)?;
    if refreshed.status.success() {
        return Ok(());
    }
    Err(CacheError::Failed {
        folder: folder.to_path_buf(),
        said: String::from_utf8_lossy(&refreshed.stderr)
            .trim()
            .to_string(),
    })
}

pub async fn resolved_face(family: &str) -> Result<ResolvedFace, ResolveError> {
    let matched = Command::new(FC_MATCH)
        .arg("--format")
        .arg(LANGUAGES_FILE_AND_INDEX)
        .arg(family)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(ResolveError::NotStarted)?;
    if !matched.status.success() {
        return Err(ResolveError::Failed {
            family: family.to_string(),
            said: String::from_utf8_lossy(&matched.stderr).trim().to_string(),
        });
    }
    String::from_utf8_lossy(&matched.stdout)
        .parse()
        .map_err(|source| ResolveError::Unreadable {
            family: family.to_string(),
            source,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resolved_face_has_its_languages_file_and_index() {
        let face: ResolvedFace = "aa|ab|und-zsye\n/fonts/Emoji.ttf\n0".parse().unwrap();
        assert_eq!(face.languages, ["aa", "ab", "und-zsye"]);
        assert!(face.has_language("und-zsye"));
        assert!(!face.has_language("und"));
        assert_eq!(face.file, Path::new("/fonts/Emoji.ttf"));
        assert_eq!(face.index_in_file, 0);
    }

    #[test]
    fn a_face_with_no_languages_has_none() {
        let face: ResolvedFace = "\n/fonts/Sans.ttf\n0".parse().unwrap();
        assert!(face.languages.is_empty());
    }

    #[test]
    fn a_named_instance_in_the_high_bits_leaves_the_index_in_the_file() {
        let in_collection: ResolvedFace = "en\n/fonts/Sans.ttc\n3".parse().unwrap();
        assert_eq!(in_collection.index_in_file, 3);
        let named_instance: ResolvedFace = "en\n/fonts/Sans.ttc\n131075".parse().unwrap();
        assert_eq!(named_instance.index_in_file, 3);
    }

    #[test]
    fn an_answer_without_a_file_or_with_a_bad_index_is_unreadable() {
        assert_eq!(
            "aa|ab\n/fonts/Emoji.ttf".parse::<ResolvedFace>(),
            Err(ParseFaceError::MissingLines)
        );
        assert!(matches!(
            "aa\n/fonts/Emoji.ttf\nfirst".parse::<ResolvedFace>(),
            Err(ParseFaceError::Index { .. })
        ));
    }
}
