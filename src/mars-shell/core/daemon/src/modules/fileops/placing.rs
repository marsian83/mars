use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

use rustix::fs::RenameFlags;
use rustix::io::Errno;

use super::super::files::trash::{LONGEST_NAME_BYTES, Trashed, cut_to_fit};
use super::job::{ClashAnswer, ItemError, JobId, ProblemCode};
use super::mounts::MountKind;
use super::removing;
use super::walking::{self, Folder};
use super::work::Work;
use crate::util::arrivals::PART_MARK;

mod free_name;
mod notes;
mod replacing;
mod swap;

pub(super) use free_name::{made_under_free_name, may_be_cut, numbered};
pub(super) use swap::{Swapped, Unswapped};

const SWAP_MARK: &str = ".mars-swap-";

#[derive(Debug)]
pub(super) enum Placed {
    Named(OsString),
    Replaced { name: OsString, old: Trashed },
    Skipped,
    KeptBothLate(OsString),
    NotReplaced,
}

#[derive(Clone, Copy)]
pub(super) struct Way<'way> {
    pub from: &'way Folder,
    pub name: &'way OsStr,
    pub into: &'way Folder,
    pub target: &'way OsStr,
}

impl<'way> Way<'way> {
    #[must_use]
    pub(super) fn within(folder: &'way Folder, temp: &'way OsStr, name: &'way OsStr) -> Way<'way> {
        Way {
            from: folder,
            name: temp,
            into: folder,
            target: name,
        }
    }

    #[must_use]
    pub(super) fn target_path(&self) -> PathBuf {
        self.into.path_of(self.target)
    }
}

pub(super) struct Placer {
    job: JobId,
    target: MountKind,
    unplaced: Vec<(PathBuf, OsString)>,
}

impl Placer {
    #[must_use]
    pub(super) fn new(job: JobId, target: MountKind) -> Placer {
        Placer {
            job,
            target,
            unplaced: Vec::new(),
        }
    }

    #[must_use]
    pub(super) fn temp_name(&self, name: &OsStr) -> OsString {
        self.marked(name, PART_MARK)
    }

    #[must_use]
    pub(super) fn temp_of<'name>(&self, temp: &'name OsStr) -> Option<&'name OsStr> {
        self.unmarked(temp, PART_MARK)
    }

    #[must_use]
    pub(super) fn aside_of<'name>(&self, aside: &'name OsStr) -> Option<&'name OsStr> {
        self.unmarked(aside, SWAP_MARK)
    }

    #[must_use]
    pub(super) fn aside_name(&self, name: &OsStr) -> OsString {
        self.marked(name, SWAP_MARK)
    }

    fn marked(&self, name: &OsStr, mark: &str) -> OsString {
        let suffix = format!("{mark}{}", self.job);
        let room = LONGEST_NAME_BYTES - 1 - suffix.len();
        let kept = cut_to_fit(name.as_bytes(), room);
        let mut temp = b".".to_vec();
        temp.extend_from_slice(kept);
        temp.extend_from_slice(suffix.as_bytes());
        OsString::from_vec(temp)
    }

    fn unmarked<'name>(&self, marked: &'name OsStr, mark: &str) -> Option<&'name OsStr> {
        let suffix = format!("{mark}{}", self.job);
        marked
            .as_bytes()
            .strip_prefix(b".")?
            .strip_suffix(suffix.as_bytes())
            .map(OsStr::from_bytes)
    }

    pub(super) fn track(&mut self, folder: &Folder, temp: &OsStr) {
        self.unplaced
            .push((folder.path.clone(), temp.to_os_string()));
    }

    pub(super) fn clean_up(&mut self) -> Result<(), ItemError> {
        while let Some((folder, temp)) = self.unplaced.pop() {
            let folder = Folder::open(&folder)?;
            match removing::remove_tree(&folder, &temp, None) {
                Ok(())
                | Err(ItemError::Problem {
                    code: ProblemCode::Gone,
                    ..
                }) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    pub(super) fn place(
        &mut self,
        work: &Work,
        way: Way<'_>,
        answer: Option<ClashAnswer>,
    ) -> Result<Placed, ItemError> {
        let placed = match self.renamed(way.from, way.name, way.into, way.target) {
            Ok(()) => Placed::Named(way.target.to_os_string()),
            Err(Errno::EXIST) => self.clashed(work, way, answer)?,
            Err(error) => return Err(error.into()),
        };
        self.forget(way.from, way.name);
        Ok(placed)
    }

    fn forget(&mut self, folder: &Folder, temp: &OsStr) {
        self.unplaced
            .retain(|(path, unplaced)| !(path == &folder.path && unplaced == temp));
    }

    pub(super) fn renamed(
        &self,
        from: &Folder,
        made: &OsStr,
        into: &Folder,
        name: &OsStr,
    ) -> Result<(), Errno> {
        match rustix::fs::renameat_with(from, made, into, name, RenameFlags::NOREPLACE) {
            Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP)
                if self.target.may_check_then_rename() =>
            {
                if into.stat_of(name).is_ok() {
                    return Err(Errno::EXIST);
                }
                rustix::fs::renameat(from, made, into, name)
            }
            other => other,
        }
    }

    fn clashed(
        &self,
        work: &Work,
        way: Way<'_>,
        answer: Option<ClashAnswer>,
    ) -> Result<Placed, ItemError> {
        let Way {
            from, name, target, ..
        } = way;
        match answer {
            Some(ClashAnswer::Skip) => {
                removing::remove_tree(from, name, None)?;
                Ok(Placed::Skipped)
            }
            Some(ClashAnswer::Replace) if replaceable(way)? => self.replaced(work, way),
            Some(_) => Ok(Placed::Named(self.kept_both(from, name, from, target)?)),
            None => Ok(Placed::KeptBothLate(
                self.kept_both(from, name, from, target)?,
            )),
        }
    }

    pub(super) fn kept_both(
        &self,
        from: &Folder,
        made: &OsStr,
        into: &Folder,
        name: &OsStr,
    ) -> Result<OsString, Errno> {
        let mut number = 2;
        loop {
            let candidate = numbered(name, number);
            match self.renamed(from, made, into, &candidate) {
                Ok(()) => return Ok(candidate),
                Err(Errno::EXIST) => number += 1,
                Err(error) => return Err(error),
            }
        }
    }
}

fn replaceable(way: Way<'_>) -> Result<bool, Errno> {
    let ours = way.from.stat_of(way.name)?;
    let theirs = way.into.stat_of(way.target)?;
    Ok(!walking::is_folder(&ours) && !walking::is_folder(&theirs))
}

#[cfg(test)]
mod tests;
