use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use rustix::fs::AtFlags;
use rustix::io::Errno;

use super::super::files::trash::{self, Untrashable};
use super::job::{Halt, ItemError, ProblemCode};
use super::undo::{Removal, Undoable};
use super::walking::Folder;
use super::work::Work;
use crate::util::fingerprint::Fingerprint;
use crate::util::own_folders::{unlocked, unlocked_folder_named};

pub(super) trait Keeper {
    fn keeps(&mut self, folder: &Folder, name: &OsStr, print: &Fingerprint) -> bool;

    fn missed(&mut self, folder: &Folder, name: &OsStr, error: Errno) -> Result<bool, ItemError>;
}

struct KeepNothing;

impl Keeper for KeepNothing {
    fn keeps(&mut self, _folder: &Folder, _name: &OsStr, _print: &Fingerprint) -> bool {
        false
    }

    fn missed(&mut self, _folder: &Folder, _name: &OsStr, error: Errno) -> Result<bool, ItemError> {
        Err(error.into())
    }
}

struct UnlockOwnFolders<'job> {
    work: &'job Work,
}

impl Keeper for UnlockOwnFolders<'_> {
    fn keeps(&mut self, _folder: &Folder, _name: &OsStr, _print: &Fingerprint) -> bool {
        false
    }

    fn missed(&mut self, folder: &Folder, name: &OsStr, error: Errno) -> Result<bool, ItemError> {
        let unlocked_parent = error == Errno::ACCESS && unlocked(folder);
        let unlocked_own = error == Errno::ACCESS && unlocked_folder_named(folder, name);
        if !unlocked_parent && !unlocked_own {
            return Err(error.into());
        }
        let work = self.work;
        removed_unless_kept(folder, name, Some(work), self)
    }
}

pub(super) fn remove_tree(
    folder: &Folder,
    name: &OsStr,
    work: Option<&Work>,
) -> Result<(), ItemError> {
    removed_unless_kept(folder, name, work, &mut KeepNothing).map(drop)
}

pub(super) fn remove_tree_unlocking(
    folder: &Folder,
    name: &OsStr,
    work: &Work,
) -> Result<(), ItemError> {
    let mut keeper = UnlockOwnFolders { work };
    removed_unless_kept(folder, name, Some(work), &mut keeper).map(drop)
}

pub(super) fn removed_unless_kept(
    folder: &Folder,
    name: &OsStr,
    work: Option<&Work>,
    keeper: &mut impl Keeper,
) -> Result<bool, ItemError> {
    if let Some(work) = work {
        work.checkpoint()?;
    }
    let print = match Fingerprint::read_at(folder, name) {
        Ok(print) => print,
        Err(error) => return keeper.missed(folder, name, error),
    };
    if keeper.keeps(folder, name, &print) {
        return Ok(false);
    }
    if print.is_folder() {
        return emptied_and_removed(folder, name, work, keeper);
    }
    match rustix::fs::unlinkat(folder, name, AtFlags::empty()) {
        Ok(()) => Ok(true),
        Err(error) => keeper.missed(folder, name, error),
    }
}

fn emptied_and_removed(
    folder: &Folder,
    name: &OsStr,
    work: Option<&Work>,
    keeper: &mut impl Keeper,
) -> Result<bool, ItemError> {
    let listed = folder
        .child(name)
        .and_then(|inside| Ok((inside.names()?, inside)));
    let (names, inside) = match listed {
        Ok(listed) => listed,
        Err(error) => return keeper.missed(folder, name, error),
    };
    let mut emptied = true;
    for child in names {
        emptied &= removed_unless_kept(&inside, &child, work, keeper)?;
    }
    if !emptied {
        return Ok(false);
    }
    match rustix::fs::unlinkat(folder, name, AtFlags::REMOVEDIR) {
        Ok(()) => Ok(true),
        Err(error) => keeper.missed(folder, name, error),
    }
}

pub(super) fn delete_all(work: &Work) -> Result<(), Halt> {
    for path in &work.request.sources {
        work.progress.set_current(name_text(path));
        let removed = Folder::holding(path)
            .map_err(ItemError::from)
            .and_then(|(folder, name)| removed_if_chosen(work, path, &folder, &name));
        work.noted(path, gone_is_fine_on_retry(work, removed))?;
        work.journal_finished(path);
        work.progress.add_item();
    }
    Ok(())
}

fn removed_if_chosen(
    work: &Work,
    path: &Path,
    folder: &Folder,
    name: &OsStr,
) -> Result<(), ItemError> {
    let now = Fingerprint::read_at(folder, name)?;
    match not_the_chosen_item(work, path, &now) {
        Some(why) => {
            work.problem(path, ProblemCode::Changed, why.into());
            Ok(())
        }
        None => remove_tree(folder, name, Some(work)),
    }
}

fn not_the_chosen_item(work: &Work, path: &Path, now: &Fingerprint) -> Option<&'static str> {
    match work.print_of_chosen(path) {
        Some(chosen) if chosen.same_item(now) => None,
        Some(_) => Some("Another item has its name now, so it was left as it is"),
        None => {
            Some("It can't be told apart from another item with its name, so it was left as it is")
        }
    }
}

enum Step {
    Skipped,
    NotChosen(&'static str),
    Refused(Untrashable),
    Recorded(trash::Recorded),
    Unrecorded(io::Error),
}

impl Step {
    fn recorded(&mut self) -> Option<&mut trash::Recorded> {
        match self {
            Step::Recorded(recorded) => Some(recorded),
            _ => None,
        }
    }
}

pub(super) fn trash_all(work: &Work) -> Result<(), Halt> {
    let table = trash::MountTable::read();
    let mut left = work.request.sources.as_slice();
    while !left.is_empty() {
        work.checkpoint()?;
        let mut batch = recorded_batch(work, &table, left);
        trash::made_durable(batch.iter_mut().filter_map(|(_, step)| step.recorded()));
        let mut done = 0;
        for (path, step) in batch {
            if work.is_held_up() {
                break;
            }
            settled(work, path, step)?;
            done += 1;
        }
        left = &left[done..];
    }
    Ok(())
}

fn recorded_batch<'paths>(
    work: &Work,
    table: &trash::MountTable,
    paths: &'paths [PathBuf],
) -> Vec<(&'paths Path, Step)> {
    let mut batch = Vec::new();
    for path in paths.iter().take(trash::TRASHED_TOGETHER) {
        let step = first_step(work, table, path);
        let unrecorded = matches!(step, Step::Unrecorded(_));
        batch.push((path.as_path(), step));
        if unrecorded {
            break;
        }
    }
    batch
}

fn read_through_its_folder(path: &Path) -> Result<Fingerprint, Errno> {
    Folder::holding(path).and_then(|(folder, name)| Fingerprint::read_at(&folder, &name))
}

fn first_step(work: &Work, table: &trash::MountTable, path: &Path) -> Step {
    match read_through_its_folder(path) {
        Err(_) if work.request.retrying => return Step::Skipped,
        Ok(now) => {
            if let Some(why) = not_the_chosen_item(work, path, &now) {
                return Step::NotChosen(why);
            }
        }
        Err(_) => {}
    }
    match work.usable_trash_in(table, path) {
        Err(why) => Step::Refused(why),
        Ok(usable) => {
            trash::recorded(path, path, &usable).map_or_else(Step::Unrecorded, Step::Recorded)
        }
    }
}

fn settled(work: &Work, path: &Path, step: Step) -> Result<(), Halt> {
    work.progress.set_current(name_text(path));
    match step {
        Step::Skipped => {}
        Step::NotChosen(why) => left_as_it_is(work, path, why),
        Step::Refused(why) => refused_trash(
            work,
            path,
            &why,
            Fingerprint::read(path).ok().map(Removal::Whole),
        ),
        Step::Recorded(recorded) => match changed_since_checked(work, path) {
            Some(why) => left_as_it_is(work, path, why),
            None => moved_in(work, path, recorded)?,
        },
        Step::Unrecorded(error) => {
            work.noted(path, Err(ItemError::from(error)))?;
            work.journal_finished(path);
        }
    }
    work.progress.add_item();
    Ok(())
}

fn moved_in(work: &Work, path: &Path, recorded: trash::Recorded) -> Result<(), Halt> {
    let moved = recorded
        .moved_in()
        .map(|trashed| work.undoable(Undoable::Trashed(trashed)))
        .map_err(ItemError::from);
    work.noted(path, moved)?;
    work.journal_finished(path);
    Ok(())
}

fn changed_since_checked(work: &Work, path: &Path) -> Option<&'static str> {
    read_through_its_folder(path)
        .ok()
        .and_then(|now| not_the_chosen_item(work, path, &now))
}

fn left_as_it_is(work: &Work, path: &Path, why: &str) {
    work.problem(path, ProblemCode::Changed, why.into());
    work.journal_finished(path);
}

pub(super) fn refused_trash(work: &Work, path: &Path, why: &Untrashable, removal: Option<Removal>) {
    let code = match why {
        Untrashable::NoTrashHere(_) => ProblemCode::NoTrashHere,
        Untrashable::Refused(_) | Untrashable::Failed(_) => ProblemCode::NoTrash,
    };
    work.problem(path, code, format!("It can't go to the Trash: {why}"));
    if let (Untrashable::NoTrashHere(_), Some(removal)) = (why, removal) {
        work.undoable(Undoable::Forever {
            path: path.to_path_buf(),
            removal,
        });
    }
}

fn gone_is_fine_on_retry(work: &Work, outcome: Result<(), ItemError>) -> Result<(), ItemError> {
    match outcome {
        Err(ItemError::Problem {
            code: ProblemCode::Gone,
            ..
        }) if work.request.retrying => Ok(()),
        other => other,
    }
}

#[must_use]
pub(super) fn name_text(path: &Path) -> Option<String> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
}
