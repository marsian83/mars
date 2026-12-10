use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use super::SealError;
use crate::medium::ListedFile;
use crate::medium::MANIFEST;
use crate::medium::MANIFEST_SIGNATURE;
use crate::medium::is_listable;
use crate::medium::sha256_of;

pub(super) fn listed_files(
    medium_root: &Path,
    listed: &[PathBuf],
) -> Result<Vec<ListedFile>, SealError> {
    let mut relative_files = Vec::new();
    for relative in listed {
        collect_files(medium_root, relative, &mut relative_files)?;
    }
    relative_files.sort();
    relative_files.dedup();
    relative_files.retain(|relative| {
        relative != Path::new(MANIFEST) && relative != Path::new(MANIFEST_SIGNATURE)
    });
    relative_files
        .into_iter()
        .map(|relative| listed_file(medium_root, relative))
        .collect()
}

fn collect_files(
    medium_root: &Path,
    relative: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), SealError> {
    let path = medium_root.join(relative);
    let read_error = |source| SealError::Read {
        path: path.clone(),
        source,
    };
    let kind = fs::symlink_metadata(&path).map_err(read_error)?.file_type();
    if kind.is_dir() {
        for entry in fs::read_dir(&path).map_err(read_error)? {
            let entry = entry.map_err(read_error)?;
            collect_files(medium_root, &relative.join(entry.file_name()), files)?;
        }
        return Ok(());
    }
    if !kind.is_file() {
        return Err(SealError::NotAFile(path));
    }
    if !is_listable(relative) {
        return Err(SealError::UnlistableName(relative.to_owned()));
    }
    files.push(relative.to_owned());
    Ok(())
}

fn listed_file(medium_root: &Path, relative: PathBuf) -> Result<ListedFile, SealError> {
    let path = medium_root.join(&relative);
    let read_error = |source| SealError::Read {
        path: path.clone(),
        source,
    };
    let bytes = fs::metadata(&path).map_err(read_error)?.len();
    let never_cancelled = AtomicBool::new(false);
    let sha256 = sha256_of(&path, &never_cancelled, &mut |_| {})
        .map_err(read_error)?
        .expect("a hash nobody cancels runs to the end");
    Ok(ListedFile {
        path: relative,
        bytes,
        sha256,
    })
}
