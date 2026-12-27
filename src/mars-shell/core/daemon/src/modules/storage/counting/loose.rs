use std::ffi::CStr;
use std::path::PathBuf;

use rustix::fs::{FileType, Stat};

use super::rows::Row;
use crate::util::tree_walk::file_type;

const LEFT_ALONE_SECONDS: i64 = 7 * 24 * 60 * 60;
const INSTALLERS: [&str; 9] = [
    ".iso",
    ".img",
    ".dmg",
    ".exe",
    ".msi",
    ".deb",
    ".rpm",
    ".apk",
    ".pkg.tar.zst",
];
const UNFINISHED: [&str; 5] = [".part", ".crdownload", ".download", ".aria2", ".opdownload"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Loose {
    Installer,
    Unfinished,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LooseFile {
    pub(super) kind: Loose,
    pub(super) path: PathBuf,
    pub(super) bytes: u64,
    pub(super) changed: i64,
}

impl Loose {
    #[must_use]
    pub(super) fn row(self) -> Row {
        match self {
            Loose::Installer => Row::Installers,
            Loose::Unfinished => Row::PartialDownloads,
        }
    }

    #[must_use]
    pub(super) fn of(name: &CStr, stat: &Stat, now: i64) -> Option<Loose> {
        let was_left_alone = now - stat.st_mtime > LEFT_ALONE_SECONDS;
        if file_type(stat) != FileType::RegularFile || !was_left_alone {
            return None;
        }
        let name = name.to_string_lossy().to_lowercase();
        let ends_with_one_of = |ends: &[&str]| ends.iter().any(|end| name.ends_with(end));
        if ends_with_one_of(&INSTALLERS) {
            Some(Loose::Installer)
        } else {
            ends_with_one_of(&UNFINISHED).then_some(Loose::Unfinished)
        }
    }
}
