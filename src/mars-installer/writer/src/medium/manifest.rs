use std::fmt;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;
use std::str;
use std::str::FromStr;

use super::MediumError;

const HEADER: &str = "mars-image-manifest 1";
const SHA256_HEX_LEN: usize = 64;
const HEX: u32 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedFile {
    pub path: PathBuf,
    pub bytes: u64,
    pub sha256: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Manifest {
    files: Vec<ListedFile>,
}

impl Manifest {
    pub(crate) fn from_files(files: Vec<ListedFile>) -> Self {
        Self { files }
    }

    #[must_use]
    pub fn files(&self) -> &[ListedFile] {
        &self.files
    }

    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|listed| listed.bytes).sum()
    }
}

#[must_use]
pub(crate) fn is_listable(relative: &Path) -> bool {
    let plain_relative = relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)));
    let one_line_name = relative
        .to_str()
        .is_some_and(|name| !name.is_empty() && !name.contains('\n'));
    plain_relative && one_line_name
}

impl FromStr for Manifest {
    type Err = MediumError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(MediumError::BadManifest { line: 1 });
        }
        let files: Result<Vec<ListedFile>, MediumError> = lines
            .enumerate()
            .map(|(index, line)| {
                listed_file(line).ok_or(MediumError::BadManifest { line: index + 2 })
            })
            .collect();
        Ok(Self { files: files? })
    }
}

fn listed_file(line: &str) -> Option<ListedFile> {
    let (sha256, rest) = line.split_once(' ')?;
    let (bytes, path) = rest.split_once(' ')?;
    let path = PathBuf::from(path);
    if !is_listable(&path) {
        return None;
    }
    Some(ListedFile {
        path,
        bytes: bytes.parse().ok()?,
        sha256: sha256_from_hex(sha256)?,
    })
}

fn sha256_from_hex(text: &str) -> Option<[u8; 32]> {
    if text.len() != SHA256_HEX_LEN {
        return None;
    }
    let mut sha256 = [0; 32];
    for (byte, pair) in sha256.iter_mut().zip(text.as_bytes().chunks_exact(2)) {
        let pair = str::from_utf8(pair).ok()?;
        if !pair.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        *byte = u8::from_str_radix(pair, HEX).ok()?;
    }
    Some(sha256)
}

impl fmt::Display for Manifest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(formatter, "{HEADER}")?;
        for listed in &self.files {
            for byte in listed.sha256 {
                write!(formatter, "{byte:02x}")?;
            }
            writeln!(formatter, " {} {}", listed.bytes, listed.path.display())?;
        }
        Ok(())
    }
}
