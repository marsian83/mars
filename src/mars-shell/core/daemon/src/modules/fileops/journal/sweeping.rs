use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::super::job::{JobId, Problem, ProblemCode};
use super::super::mounts::MountKind;
use super::super::placing::{self, Placer};
use super::super::removing;
use super::super::walking::Folder;

#[must_use]
pub(in super::super) fn parts_removed(folders: &[PathBuf], job: u64) -> Vec<Problem> {
    folders
        .iter()
        .flat_map(|folder| swept(folder, JobId(job)))
        .collect()
}

fn swept(folder: &Path, job: JobId) -> Vec<Problem> {
    let opened = match Folder::open(folder) {
        Ok(opened) => opened,
        Err(rustix::io::Errno::NOENT) => return Vec::new(),
        Err(_) => return vec![unremoved(folder)],
    };
    let Ok(names) = opened.names() else {
        return vec![unremoved(folder)];
    };
    let placer = Placer::new(job, MountKind::of(folder));
    let mut problems = Vec::new();
    let mut removed = true;
    for name in names {
        if let Some(target) = placer.aside_of(&name) {
            problems.extend(set_aside_again(&placer, &opened, &name, target));
        } else if placer.temp_of(&name).is_some() {
            removed &= removing::remove_tree(&opened, &name, None).is_ok();
        }
    }
    if !removed {
        problems.push(unremoved(folder));
    }
    problems
}

fn set_aside_again(
    placer: &Placer,
    folder: &Folder,
    aside: &OsStr,
    target: &OsStr,
) -> Option<Problem> {
    let stopped = "The shell stopped while it was moving or replacing this";
    let (code, msg) = match placer.renamed(folder, aside, folder, target) {
        Ok(()) if !placing::may_be_cut(aside) => return None,
        Ok(()) => (
            ProblemCode::CutOff,
            format!(
                "{stopped}; its name may have been shortened; it is back as {}",
                target.to_string_lossy()
            ),
        ),
        Err(_) => match placer.kept_both(folder, aside, folder, target) {
            Ok(kept) => (
                ProblemCode::KeptBoth,
                format!(
                    "{stopped}; kept both, the other as {}",
                    kept.to_string_lossy()
                ),
            ),
            Err(error) => (
                ProblemCode::Failed,
                format!(
                    "{stopped}; the other file is left at {} ({error})",
                    folder.path_of(aside).display()
                ),
            ),
        },
    };
    Some(Problem {
        path: folder.path_of(target),
        code,
        msg,
    })
}

fn unremoved(folder: &Path) -> Problem {
    Problem {
        path: folder.to_path_buf(),
        code: ProblemCode::Failed,
        msg: "Unfinished pieces here couldn't be removed".into(),
    }
}
