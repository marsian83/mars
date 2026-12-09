use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};

use super::super::super::fileops::mounts::MountKind;

const MOST_LINKS: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mount {
    pub top: PathBuf,
    pub file_system: String,
    pub super_options: String,
    pub read_only: bool,
}

#[must_use]
pub(crate) fn mounts(table: impl AsRef<[u8]>) -> Vec<Mount> {
    table
        .as_ref()
        .split(|byte| *byte == b'\n')
        .filter_map(mount_line)
        .collect()
}

fn mount_line(line: &[u8]) -> Option<Mount> {
    let split = line.windows(3).position(|window| window == b" - ")?;
    let (before, after) = (&line[..split], &line[split + 3..]);
    let fields: Vec<&[u8]> = before.split(|byte| *byte == b' ').collect();
    let read_only = fields
        .get(5)?
        .split(|byte| *byte == b',')
        .any(|option| option == b"ro");
    let mut described = after.split(|byte| *byte == b' ');
    let file_system = String::from_utf8_lossy(described.next()?).into_owned();
    let super_options = String::from_utf8_lossy(described.nth(1).unwrap_or_default()).into_owned();
    Some(Mount {
        top: PathBuf::from(OsString::from_vec(unescape_octal(fields.get(4)?))),
        file_system,
        super_options,
        read_only,
    })
}

fn unescape_octal(field: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(field.len());
    let mut at = 0;
    while at < field.len() {
        let code = (field[at] == b'\\')
            .then(|| field.get(at + 1..at + 4))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        if let Some(code) = code {
            out.push(code);
            at += 4;
        } else {
            out.push(field[at]);
            at += 1;
        }
    }
    out
}

pub(super) fn mount_of<'table>(mounts: &'table [Mount], path: &Path) -> Option<&'table Mount> {
    mounts
        .iter()
        .filter(|mount| path.starts_with(&mount.top))
        .max_by_key(|mount| mount.top.as_os_str().len())
}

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
