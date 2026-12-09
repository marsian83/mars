use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use super::entry::Entry;
use super::entry_file::entry;
use super::{App, path_dirs};

const MOST_DASHES_TRIED: usize = 4;

#[must_use]
pub(crate) fn all(dirs: &[PathBuf], langs: &[String], path: &[PathBuf]) -> Vec<Entry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in dirs {
        let apps = dir.join("applications");
        let mut files = Vec::new();
        walk(&apps, &apps, &mut files);
        files.sort();
        for (id, file) in files {
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(found) = fs::read_to_string(&file)
                .ok()
                .and_then(|text| entry(&id, &text, langs, path))
            {
                out.push(Entry {
                    data_dir: dir.clone(),
                    file,
                    ..found
                });
            }
        }
    }
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(listing) = fs::read_dir(dir) else {
        return;
    };
    for dir_entry in listing.flatten() {
        let path = dir_entry.path();
        if dir_entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            walk(root, &path, out);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "desktop")
            && let Ok(relative) = path.strip_prefix(root)
        {
            out.push((relative.to_string_lossy().replace('/', "-"), path));
        }
    }
}

#[must_use]
pub(crate) fn find(ids: &[String], dirs: &[PathBuf], langs: &[String]) -> Option<App> {
    let path = path_dirs();
    ids.iter().find_map(|id| lookup(id, dirs, langs, &path))
}

fn lookup(id: &str, dirs: &[PathBuf], langs: &[String], path: &[PathBuf]) -> Option<App> {
    if !id.ends_with(".desktop") || id.contains('/') {
        return None;
    }
    for dir in dirs {
        let apps = dir.join("applications");
        for relative in candidates(id) {
            if let Ok(text) = fs::read_to_string(apps.join(&relative)) {
                return load(&text, langs, path);
            }
        }
    }
    None
}

fn candidates(id: &str) -> Vec<String> {
    let mut out = vec![id.to_string()];
    let dashes: Vec<usize> = id
        .match_indices('-')
        .map(|(at, _)| at)
        .take(MOST_DASHES_TRIED)
        .collect();
    for mask in 1_u32..(1 << dashes.len()) {
        let mut candidate = id.to_string().into_bytes();
        for (bit, &at) in dashes.iter().enumerate() {
            if mask & (1 << bit) != 0 {
                candidate[at] = b'/';
            }
        }
        out.push(String::from_utf8(candidate).expect("an ASCII dash replaced by a slash"));
    }
    out
}

fn load(text: &str, langs: &[String], path: &[PathBuf]) -> Option<App> {
    entry("", text, langs, path).map(|found| App::of(&found))
}
