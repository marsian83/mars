use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::placement::Placement;
use super::{STEREO, VARIANTS};

pub(super) async fn swept(folder: &Path, kept: &Placement) {
    let folder = folder.to_path_buf();
    let kept = kept.clone();
    if let Err(error) = tokio::task::spawn_blocking(move || sweep(&folder, &kept)).await {
        log::warn!("sweeping the sounds: {error}");
    }
}

pub(super) fn sweep(folder: &Path, kept: &Placement) {
    let mut in_use: BTreeMap<PathBuf, BTreeSet<&str>> = BTreeMap::new();
    for (slot, placed) in &kept.0 {
        in_use
            .entry(slot.dir(folder))
            .or_default()
            .insert(placed.file.as_str());
    }
    let stereo = folder.join(STEREO);
    swept_files(&stereo, in_use.get(&stereo));
    let variants = folder.join(VARIANTS);
    let Ok(entries) = fs::read_dir(&variants) else {
        return;
    };
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        match in_use.get(&path) {
            Some(names) => swept_files(&path, Some(names)),
            None => removed(&path),
        }
    }
    removed_if_empty(&variants);
}

fn swept_files(dir: &Path, kept: Option<&BTreeSet<&str>>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        if name
            .to_str()
            .is_some_and(|name| kept.is_some_and(|kept| kept.contains(name)))
        {
            continue;
        }
        removed(&entry.path());
    }
}

fn removed(path: &Path) {
    let gone = if path.is_dir() && !path.is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    if let Err(error) = gone {
        log::warn!("{}: {error}", path.display());
    }
}

fn removed_if_empty(dir: &Path) {
    match fs::remove_dir(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {}
        Err(error) => log::warn!("{}: {error}", dir.display()),
    }
}
