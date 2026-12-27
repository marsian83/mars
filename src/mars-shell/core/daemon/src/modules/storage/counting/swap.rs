use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

const IN_USE: &str = "proc/swaps";
const NAMED_IN: [&str; 2] = ["etc/fstab", "proc/cmdline"];
const UNITS: &str = "etc/systemd/system";
const UNIT_SUFFIX: &str = "swap";
const FOLDERS: [&str; 2] = ["", "swap"];
const STARTS_WITH: &str = "swap";
const SMALLEST: u64 = 100_000_000;
const OPEN_TO_OTHERS: u32 = 0o077;
const BLOCK_BYTES: u64 = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SwapFile {
    pub(super) path: PathBuf,
    pub(super) bytes: u64,
    pub(super) changed: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct SwapFiles {
    pub(super) used: Vec<SwapFile>,
    pub(super) unused: Vec<SwapFile>,
}

fn used_files(root: &Path, swaps: &str) -> Vec<SwapFile> {
    swaps
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (path, kind, kilobytes) = (words.next()?, words.next()?, words.next()?);
            if kind != "file" {
                return None;
            }
            let path = root.join(path.trim_start_matches('/'));
            let said = kilobytes.parse::<u64>().ok()? * 1024;
            let known = fs::symlink_metadata(&path).ok();
            Some(SwapFile {
                bytes: known
                    .as_ref()
                    .map_or(said, |file| file.blocks() * BLOCK_BYTES),
                changed: known.map_or(0, |file| file.mtime()),
                path,
            })
        })
        .collect()
}

fn texts_that_name_swap(root: &Path) -> Option<String> {
    let mut text = String::new();
    for file in NAMED_IN {
        text += &fs::read_to_string(root.join(file)).ok()?;
        text.push('\n');
    }
    for unit in fs::read_dir(root.join(UNITS)).ok()?.flatten() {
        if unit
            .path()
            .extension()
            .is_some_and(|end| end == UNIT_SUFFIX)
        {
            text += &fs::read_to_string(unit.path()).ok()?;
            text.push('\n');
        }
    }
    Some(text)
}

fn looks_like_swap(entry: &fs::DirEntry) -> Option<SwapFile> {
    let file = entry.metadata().ok()?;
    let is_swap = entry.file_name().to_string_lossy().starts_with(STARTS_WITH)
        && file.is_file()
        && file.uid() == 0
        && file.mode() & OPEN_TO_OTHERS == 0
        && file.len() >= SMALLEST;
    is_swap.then(|| SwapFile {
        path: entry.path(),
        bytes: file.blocks() * BLOCK_BYTES,
        changed: file.mtime(),
    })
}

#[must_use]
pub(super) fn swap_files(root: &Path) -> SwapFiles {
    let Ok(swaps) = fs::read_to_string(root.join(IN_USE)) else {
        return SwapFiles::default();
    };
    let used = used_files(root, &swaps);
    let Some(named) = texts_that_name_swap(root) else {
        return SwapFiles {
            used,
            unused: Vec::new(),
        };
    };
    let unused = FOLDERS
        .iter()
        .filter_map(|folder| fs::read_dir(root.join(folder)).ok())
        .flat_map(Iterator::flatten)
        .filter_map(|entry| looks_like_swap(&entry))
        .filter(|file| {
            let seen_from_the_root =
                Path::new("/").join(file.path.strip_prefix(root).unwrap_or(&file.path));
            let is_named = named
                .split_whitespace()
                .any(|word| word.ends_with(&*seen_from_the_root.to_string_lossy()));
            !is_named && !used.iter().any(|other| other.path == file.path)
        })
        .collect();
    SwapFiles { used, unused }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swap_file_in_use_is_found_with_its_size() {
        let root = std::env::temp_dir().join(format!("mars-swap-{}", std::process::id()));
        fs::create_dir_all(root.join("proc")).unwrap();
        fs::write(
            root.join(IN_USE),
            "Filename Type Size Used Priority\n/swapfile file 2048 0 -2\n/dev/zram0 partition 9 0 5\n",
        )
        .unwrap();
        let found = swap_files(&root);
        assert_eq!(found.used.len(), 1);
        assert_eq!(found.used[0].bytes, 2048 * 1024);
        assert!(found.unused.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }
}
