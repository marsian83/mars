use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use rustix::fs::{CWD, RenameFlags};
use rustix::process::{Resource, Rlimit};
use serde_json::{Value, json};

use super::super::child::{Picks, Refusal, refusal};
use super::WorkFolder;
use super::running::{each_entry_under, run_unpacking};

pub(in super::super) fn extracted(
    archive: &Path,
    password: &str,
    picks: &Picks,
    limit: u64,
    noted: &mut dyn FnMut(f64),
) -> Result<Value, Refusal> {
    rustix::process::setrlimit(
        Resource::Fsize,
        Rlimit {
            current: Some(limit),
            maximum: Some(limit),
        },
    )
    .map_err(|error| refusal("failed", error.to_string()))?;
    let work = WorkFolder::new(limit);
    let outcome = unpacked_and_moved(archive, password, picks, &work, noted);
    match fs::remove_dir_all(&work.path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => log::debug!("archives: {} stays: {error}", work.path.display()),
    }
    outcome
}

fn unpacked_and_moved(
    archive: &Path,
    password: &str,
    picks: &Picks,
    work: &WorkFolder,
    noted: &mut dyn FnMut(f64),
) -> Result<Value, Refusal> {
    let out = format!("-o{}", work.path.display());
    let mut args: Vec<&OsStr> = [
        "x",
        "-bsp1",
        "-bso0",
        "-y",
        "-spd",
        "-sccUTF-8",
        out.as_str(),
        "--",
    ]
    .into_iter()
    .map(OsStr::new)
    .collect();
    args.push(archive.as_os_str());
    args.extend(picks.inner.iter().map(OsStr::new));
    run_unpacking(&args, password, work, noted)?;
    let work = &work.path;
    let moves: Vec<(PathBuf, PathBuf)> = if picks.inner.is_empty() {
        let from = work.join(&picks.strip);
        fs::read_dir(&from)?
            .map(|found| {
                found.map(|found| (from.join(found.file_name()), found.file_name().into()))
            })
            .collect::<Result<_, _>>()?
    } else {
        picks
            .inner
            .iter()
            .filter_map(|pick| Some((work.join(pick), PathBuf::from(picks.landing(pick)?))))
            .collect()
    };
    let mut entries = 0_u64;
    let mut landed = Vec::new();
    for (from, to) in moves {
        if from.symlink_metadata().is_err() {
            continue;
        }
        if let Some(parent) = to.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        match to.symlink_metadata() {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&to)?,
            Ok(_) => fs::remove_file(&to)?,
            Err(_) => {}
        }
        rustix::fs::renameat_with(CWD, &from, CWD, &to, RenameFlags::NOREPLACE)
            .map_err(io::Error::from)?;
        landed.push(to);
        entries += 1;
    }
    let unpacking = std::env::current_dir()?.join(work);
    for landing in &landed {
        links_restored(landing, &unpacking)?;
    }
    Ok(json!({"bytes": 0, "entries": entries, "refused": 0}))
}

pub(super) fn links_restored(landing: &Path, unpacking: &Path) -> io::Result<()> {
    let Ok(meta) = landing.symlink_metadata() else {
        return Ok(());
    };
    if meta.is_symlink() {
        return link_restored(landing, unpacking);
    }
    if !meta.is_dir() {
        return Ok(());
    }
    each_entry_under(landing, &mut |entry| {
        if entry.file_type().is_ok_and(|kind| kind.is_symlink()) {
            link_restored(&entry.path(), unpacking)?;
        }
        Ok(())
    })
}

fn link_restored(link: &Path, unpacking: &Path) -> io::Result<()> {
    let target = match fs::read_link(link) {
        Ok(target) => target,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let Ok(stored) = target.strip_prefix(unpacking) else {
        return Ok(());
    };
    match fs::remove_file(link) {
        Ok(()) => std::os::unix::fs::symlink(Path::new("/").join(stored), link),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
