use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::look;

const HIDDEN: &str = ".";
const NAME_END: char = '.';

pub(super) fn installed_swept(icons: &Path, kept: &[String]) -> io::Result<Vec<PathBuf>> {
    removed_where(icons, |name| {
        look::generated_name(name) && !is_named(kept, name)
    })
}

pub(super) fn unfinished_swept(icons: &Path, building: &[String]) -> io::Result<Vec<PathBuf>> {
    removed_where(icons, |name| {
        name.strip_prefix(HIDDEN)
            .and_then(name_before_suffix)
            .is_some_and(|built| look::generated_name(built) && !is_named(building, built))
    })
}

pub(super) fn work_swept(work: &Path, building: &[String]) -> io::Result<Vec<PathBuf>> {
    removed_where(work, |name| {
        name_before_suffix(name).is_none_or(|built| !is_named(building, built))
    })
}

fn name_before_suffix(name: &str) -> Option<&str> {
    name.split_once(NAME_END).map(|(before, _)| before)
}

fn is_named(names: &[String], name: &str) -> bool {
    names.iter().any(|listed| listed == name)
}

fn removed_where(folder: &Path, unwanted: impl Fn(&str) -> bool) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut removed = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !unwanted(name) || !entry.file_type()?.is_dir() {
            continue;
        }
        let path = entry.path();
        match fs::remove_dir_all(&path) {
            Ok(()) => removed.push(path),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(removed)
}
