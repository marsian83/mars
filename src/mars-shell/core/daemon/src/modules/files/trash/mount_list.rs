use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

use super::super::super::fileops::mounts::MountKind;
use crate::util::mount_table::{Mount, mount_of};

const MOST_LINKS: usize = 40;

#[must_use]
pub(super) fn real_entry(path: &Path, untouched: &[Mount]) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => real_folder(parent, untouched).join(name),
        _ => path.to_path_buf(),
    }
}

#[must_use]
pub(super) fn real_folder(path: &Path, untouched: &[Mount]) -> PathBuf {
    let mut real = PathBuf::from(if path.is_absolute() { "/" } else { "" });
    let mut ahead = parts_of(path);
    let mut links = 0;
    while let Some(part) = ahead.pop() {
        if part == ".." {
            real.pop();
            continue;
        }
        let next = real.join(&part);
        let target = (links < MOST_LINKS && touchable(&next, untouched))
            .then(|| fs::read_link(&next).ok())
            .flatten();
        let Some(target) = target else {
            real = next;
            continue;
        };
        links += 1;
        if target.is_absolute() {
            real = PathBuf::from("/");
        }
        ahead.extend(parts_of(&target));
    }
    real
}

fn parts_of(path: &Path) -> Vec<OsString> {
    path.components()
        .rev()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_os_string()),
            Component::ParentDir => Some(OsString::from("..")),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => None,
        })
        .collect()
}

fn touchable(path: &Path, untouched: &[Mount]) -> bool {
    !mount_of(untouched, path).is_some_and(|mount| {
        MountKind::from_file_system(&mount.file_system).known_by_its_path_only()
    })
}
