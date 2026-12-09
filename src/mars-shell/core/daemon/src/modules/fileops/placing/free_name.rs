use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use super::super::super::files::trash::{LONGEST_NAME_BYTES, cut_to_fit};

const WHOLE_SUFFIXES: &[&str] = &[".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"];
const LONGEST_CHAR_BYTES: usize = 4;

#[must_use]
pub(in super::super) fn may_be_cut(marked: &OsStr) -> bool {
    marked.len() + LONGEST_CHAR_BYTES > LONGEST_NAME_BYTES
}

pub(in super::super) fn made_under_free_name<Made>(
    folder: &Path,
    wanted: &OsStr,
    make: impl Fn(&Path) -> io::Result<Made>,
) -> io::Result<(PathBuf, Made)> {
    let mut number = 1;
    loop {
        let path = if number == 1 {
            folder.join(wanted)
        } else {
            folder.join(numbered(wanted, number))
        };
        match make(&path) {
            Ok(made) => return Ok((path, made)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

#[must_use]
pub(in super::super) fn numbered(name: &OsStr, number: u32) -> OsString {
    let bytes = name.as_bytes();
    let number = format!(" {number}");
    let (stem, suffix) = bytes.split_at(suffix_at(bytes, number.len()));
    let room = LONGEST_NAME_BYTES - number.len() - suffix.len();
    let mut numbered = cut_to_fit(stem, room).to_vec();
    numbered.extend_from_slice(number.as_bytes());
    numbered.extend_from_slice(suffix);
    OsString::from_vec(numbered)
}

fn suffix_at(name: &[u8], number_bytes: usize) -> usize {
    let lower = name.to_ascii_lowercase();
    WHOLE_SUFFIXES
        .iter()
        .find(|suffix| lower.ends_with(suffix.as_bytes()) && lower.len() > suffix.len())
        .map(|suffix| name.len() - suffix.len())
        .or_else(|| {
            name.iter()
                .rposition(|byte| *byte == b'.')
                .filter(|at| *at > 0)
        })
        .filter(|at| name.len() - at + number_bytes < LONGEST_NAME_BYTES)
        .unwrap_or(name.len())
}
