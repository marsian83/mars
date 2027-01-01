use std::borrow::Cow;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::Path;

use rustix::fs::{CWD, Gid, Mode, RenameFlags};
use rustix::io::Errno;

use super::super::files::moving::MoveError;
use super::super::files::trash::{self, MountTable, RestoreError};
use super::super::props::permissions::{Before, Handle};
use super::clash_list::Answers;
use super::job::{ClashAnswer, Halt, ItemError, JobKind, Phase, ProblemCode};
use super::manifest::Manifest;
use super::mounts::MountKind;
use super::progress::Totals;
use super::putting_aside::{MadeByTheJob, put_aside};
use super::removing::{self, Keeper, name_text};
use super::renaming;
use super::tree_copy::Copier;
use super::tree_move;
use super::undo::{MergedFolder, Removal, UndoPlan, Undoable};
use super::walking::Folder;
use super::work::Work;
use crate::util::fingerprint::{Fingerprint, ItemId};

const FOLDER_GONE: &str = "Its folder is gone, so it stays in the Trash; restoring it from the Trash makes the folder again";
const PARTLY_TAKEN: &str = "Some of it has an old name that is taken now, so that stayed";

pub(super) fn undo_all(work: &Work, plan: &UndoPlan) -> Result<(), Halt> {
    if plan.undoes == Some(JobKind::Rename) {
        return renaming::renamed_back(work, plan);
    }
    work.enter(Phase::Running);
    work.progress.set_totals(Totals {
        items: plan.items.len() as u64,
        bytes: 0,
    });
    let table = MountTable::read();
    folders_made_again(work, &plan.items)?;
    let (put_backs, others): (Vec<_>, Vec<_>) = plan
        .items
        .iter()
        .partition(|item| matches!(item, Undoable::Trashed(_)));
    let moved_here = plan.items.iter().filter_map(moved_to).collect();
    let mut made_in_a_row = Vec::new();
    for item in others.into_iter().chain(put_backs) {
        if let Some(made) = MadeByTheJob::in_item(item, plan.undoes) {
            made_in_a_row.push(made);
            continue;
        }
        put_aside(work, &table, &made_in_a_row)?;
        made_in_a_row.clear();
        work.checkpoint()?;
        undone_alone(work, item, &moved_here)?;
    }
    put_aside(work, &table, &made_in_a_row)
}

fn moved_to(item: &Undoable) -> Option<&Path> {
    match item {
        Undoable::Placed { now_at, .. } => Some(now_at),
        _ => None,
    }
}

fn folders_made_again(work: &Work, items: &[Undoable]) -> Result<(), Halt> {
    let come_back_whole: HashSet<&Path> = items.iter().filter_map(came_from).collect();
    let mut emptied: Vec<&MergedFolder> = items
        .iter()
        .filter_map(|item| match item {
            Undoable::Emptied(folder) => Some(folder),
            _ => None,
        })
        .filter(|folder| !(folder.path.ancestors()).any(|at| come_back_whole.contains(at)))
        .collect();
    emptied.sort_by_key(|folder| &folder.path);
    for folder in emptied {
        work.checkpoint()?;
        match made_again(folder) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(error) => work.noted(&folder.path, Err(error.into()))?,
        }
    }
    Ok(())
}

fn came_from(item: &Undoable) -> Option<&Path> {
    match item {
        Undoable::Placed { came_from, .. } => Some(came_from),
        _ => None,
    }
}

fn made_again(folder: &MergedFolder) -> Result<(), Errno> {
    let (into, name) = Folder::holding(&folder.path)?;
    rustix::fs::mkdirat(&into, &name, Mode::RWXU)?;
    let made = into.child(&name)?;
    rustix::fs::fchown(&made, None, Some(Gid::from_raw(folder.before.gid)))?;
    rustix::fs::fchmod(&made, Mode::from_raw_mode(folder.before.mode))
}

fn undone_alone(work: &Work, item: &Undoable, moved_here: &HashSet<&Path>) -> Result<(), Halt> {
    work.progress.set_current(name_text(item.shown_path()));
    match item {
        Undoable::Trashed(trashed) => put_back(work, trashed),
        Undoable::Mode {
            path,
            print,
            before,
        } => mode_put_back(work, path, *print, *before),
        Undoable::Placed {
            now_at,
            came_from,
            print,
            copied_from,
            ..
        } => {
            let same = Fingerprint::read(now_at).is_ok_and(|now| now.same_item(print));
            if same {
                moved_back(work, now_at, came_from, *copied_from)?;
            } else if !went_back_in_its_folder(moved_here, now_at, came_from) {
                changed(work, now_at);
            }
        }
        Undoable::Made { path, print, .. } => folder_removed(work, path, *print)?,
        Undoable::Forever { path, removal } => deleted_for_good(work, path, removal)?,
        Undoable::Emptied(_) => {}
    }
    work.progress.add_item();
    Ok(())
}

fn put_back(work: &Work, trashed: &trash::Trashed) {
    let path = &trashed.original;
    match trash::restored(trashed) {
        Ok(()) => {}
        Err(RestoreError::Gone) => {
            work.problem(path, ProblemCode::Changed, RestoreError::Gone.to_string());
        }
        Err(RestoreError::Move(MoveError::Taken)) => work.problem(
            path,
            ProblemCode::Exists,
            "Another item has its name now, so it stays in the Trash".into(),
        ),
        Err(RestoreError::Move(MoveError::Failed(error)))
            if error.kind() == std::io::ErrorKind::NotFound =>
        {
            work.problem(path, ProblemCode::Failed, FOLDER_GONE.into());
        }
        Err(error) => work.problem(path, ProblemCode::Failed, error.to_string()),
    }
}

fn mode_put_back(work: &Work, path: &Path, print: Fingerprint, before: Before) {
    let handle = Handle::at_path(path)
        .ok()
        .filter(|handle| handle.print().is_ok_and(|now| now.same_item(&print)));
    let Some(handle) = handle else {
        return changed(work, path);
    };
    if let Err(error) = handle.put_back(before) {
        work.problem(path, ProblemCode::Failed, error.to_string());
    }
}

fn folder_removed(work: &Work, path: &Path, print: Fingerprint) -> Result<(), Halt> {
    if !Fingerprint::read(path).is_ok_and(|now| now.same_item(&print)) {
        changed(work, path);
        return Ok(());
    }
    match rustix::fs::rmdir(path) {
        Err(Errno::NOTEMPTY | Errno::EXIST) => {
            changed(work, path);
            Ok(())
        }
        outcome => work.noted(path, outcome.map_err(ItemError::from)),
    }
}

fn deleted_for_good(work: &Work, path: &Path, removal: &Removal) -> Result<(), Halt> {
    match removal {
        Removal::Whole(print) => deleted_whole(work, path, print),
        Removal::AsMade(made) => deleted_as_made(work, path, made),
    }
}

fn deleted_whole(work: &Work, path: &Path, print: &Fingerprint) -> Result<(), Halt> {
    if !Fingerprint::read(path).is_ok_and(|now| now.untouched(print)) {
        changed(work, path);
        return Ok(());
    }
    let removed = Folder::holding(path)
        .map_err(ItemError::from)
        .and_then(|(folder, name)| removing::remove_tree(&folder, &name, Some(work)));
    work.noted(path, removed)
}

fn deleted_as_made(work: &Work, path: &Path, made: &Manifest) -> Result<(), Halt> {
    let mut keeper = AsMade {
        work,
        top: path,
        made,
    };
    let removed = Folder::holding(path)
        .map_err(ItemError::from)
        .and_then(|(folder, name)| {
            removing::removed_unless_kept(&folder, &name, Some(work), &mut keeper)
        })
        .map(drop);
    work.noted(path, removed)
}

struct AsMade<'undo> {
    work: &'undo Work,
    top: &'undo Path,
    made: &'undo Manifest,
}

impl Keeper for AsMade<'_> {
    fn keeps(&mut self, folder: &Folder, name: &OsStr, print: &Fingerprint) -> bool {
        let path = folder.path_of(name);
        let ours = path
            .strip_prefix(self.top)
            .is_ok_and(|inside| self.made.still_as_made(inside, print));
        if !ours {
            changed(self.work, &path);
        }
        !ours
    }

    fn missed(&mut self, folder: &Folder, name: &OsStr, error: Errno) -> Result<bool, ItemError> {
        let path = folder.path_of(name);
        match error {
            Errno::NOENT | Errno::NOTEMPTY | Errno::EXIST => changed(self.work, &path),
            error => self.work.noted(&path, Err(error.into()))?,
        }
        Ok(false)
    }
}

fn moved_back(
    work: &Work,
    now_at: &Path,
    came_from: &Path,
    copied_from: Option<ItemId>,
) -> Result<(), Halt> {
    match rustix::fs::renameat_with(CWD, now_at, CWD, came_from, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        Err(Errno::EXIST) => {
            name_taken(work, came_from);
            Ok(())
        }
        Err(Errno::XDEV)
            if Fingerprint::read(came_from).is_ok_and(|there| {
                copied_from.is_none_or(|left| !left.is_surely(there.item()))
            }) =>
        {
            name_taken(work, came_from);
            Ok(())
        }
        Err(Errno::XDEV) => moved_across_back(work, now_at, came_from),
        Err(error) => work.noted(now_at, Err(ItemError::from(error))),
    }
}

fn went_back_in_its_folder(moved_here: &HashSet<&Path>, now_at: &Path, came_from: &Path) -> bool {
    Fingerprint::read(now_at).is_err()
        && Fingerprint::read(came_from).is_ok()
        && now_at
            .ancestors()
            .skip(1)
            .any(|folder| moved_here.contains(folder))
}

fn name_taken(work: &Work, came_from: &Path) {
    work.problem(
        came_from,
        ProblemCode::Exists,
        "Another item has its old name now, so it stayed".into(),
    );
}

fn moved_across_back(work: &Work, now_at: &Path, came_from: &Path) -> Result<(), Halt> {
    if now_at.file_name() != came_from.file_name() {
        work.problem(
            now_at,
            ProblemCode::Failed,
            "It got a new name on arrival, so it can't go back across drives".into(),
        );
        return Ok(());
    }
    let into = came_from.parent().unwrap_or(Path::new("/"));
    let opened = Folder::holding(now_at).and_then(|found| Ok((found, Folder::open(into)?)));
    let ((from, name), into) = match opened {
        Ok(opened) => opened,
        Err(error) => return work.noted(now_at, Err(ItemError::from(error))),
    };
    let mut copier = Copier::new(work, MountKind::of(into.path.as_path()));
    copier.answers = Cow::Owned(Answers::always(ClashAnswer::Skip));
    let moved = tree_move::move_item(&mut copier, &from, &name, &into);
    if copier.skips > 0 {
        work.problem(came_from, ProblemCode::Exists, PARTLY_TAKEN.into());
    }
    let cleaned = copier.placer.clean_up();
    work.noted(&into.path, cleaned)?;
    moved
}

pub(super) fn changed(work: &Work, path: &Path) {
    work.problem(
        path,
        ProblemCode::Changed,
        "It changed since then, so it was left as it is".into(),
    );
}
