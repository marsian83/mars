use std::ffi::{OsStr, OsString};
use std::fmt::Display;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, RenameFlags};
use rustix::io::Errno;

use super::super::files::trash::{
    self, LONGEST_NAME_BYTES, Trashed, Untrashable, Usable, cut_to_fit,
};
use super::job::{ClashAnswer, ItemError, JobId, ProblemCode};
use super::mounts::MountKind;
use super::removing;
use super::walking::{self, Folder};
use super::work::Work;
use crate::util::arrivals::PART_MARK;
use crate::util::fingerprint::Fingerprint;

const WHOLE_SUFFIXES: &[&str] = &[".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"];

const SWAP_MARK: &str = ".mars-swap-";
const LONGEST_CHAR_BYTES: usize = 4;

#[derive(Debug)]
pub(super) enum Placed {
    Named(OsString),
    Replaced { name: OsString, old: Trashed },
    Skipped,
    KeptBothLate(OsString),
    NotReplaced,
}

#[derive(Debug)]
pub(super) enum Swapped {
    Trashed(Trashed),
    InPlace,
    NotReplaced,
}

enum SwappedBack {
    Fully,
    Partly,
    NewStayed,
}

pub(super) enum Unswapped {
    Refused(Errno),
    Stranded,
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

pub(super) struct Swap<'swap> {
    placer: &'swap Placer,
    work: &'swap Work,
    way: Way<'swap>,
    aside: OsString,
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

    fn replaced(&self, work: &Work, way: Way<'_>) -> Result<Placed, ItemError> {
        Ok(match self.replaced_by(work, way)? {
            Swapped::Trashed(old) => Placed::Replaced {
                name: way.target.to_os_string(),
                old,
            },
            Swapped::InPlace => Placed::Named(way.target.to_os_string()),
            Swapped::NotReplaced => {
                match removing::remove_tree(way.from, way.name, None) {
                    Ok(())
                    | Err(ItemError::Problem {
                        code: ProblemCode::Gone,
                        ..
                    }) => {}
                    Err(error) => return Err(error),
                }
                Placed::NotReplaced
            }
        })
    }

    pub(super) fn replaced_by(&self, work: &Work, way: Way<'_>) -> Result<Swapped, ItemError> {
        match self.swapped(work, way) {
            Ok(swap) => Ok(swap.settled()),
            Err(Unswapped::Stranded) => Ok(Swapped::NotReplaced),
            Err(Unswapped::Refused(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP)) => {
                self.replaced_without_exchange(work, way)
            }
            Err(Unswapped::Refused(error)) => Err(error.into()),
        }
    }

    pub(super) fn replaced_without_exchange(
        &self,
        work: &Work,
        way: Way<'_>,
    ) -> Result<Swapped, ItemError> {
        let target = way.target_path();
        match work.usable_trash(&target) {
            Ok(usable) => Ok(self.trashed_then_renamed(work, way, &usable)),
            Err(Untrashable::NoTrashHere(_)) => {
                rustix::fs::renameat(way.from, way.name, way.into, way.target)?;
                note_replaced_for_good(work, &target);
                Ok(Swapped::InPlace)
            }
            Err(why) => {
                note_not_replaced(work, &target, &why);
                Ok(Swapped::NotReplaced)
            }
        }
    }

    fn trashed_then_renamed(&self, work: &Work, way: Way<'_>, usable: &Usable) -> Swapped {
        let target = way.target_path();
        work.journal_replacing(&target);
        let old = match work.trashed(&target, usable) {
            Ok(old) => old,
            Err(why) => {
                work.journal_replaced();
                note_not_replaced(work, &target, &why);
                return Swapped::NotReplaced;
            }
        };
        let renamed = self.renamed(way.from, way.name, way.into, way.target);
        if let Err(error) = &renamed {
            put_back(
                work,
                &old,
                &format!("The new one couldn't take the name ({error})"),
            );
        }
        work.journal_replaced();
        match renamed {
            Ok(()) => Swapped::Trashed(old),
            Err(_) => Swapped::NotReplaced,
        }
    }

    pub(super) fn swapped<'swap>(
        &'swap self,
        work: &'swap Work,
        way: Way<'swap>,
    ) -> Result<Swap<'swap>, Unswapped> {
        let Way {
            from,
            name,
            into,
            target,
        } = way;
        let aside = self.aside_name(target);
        work.journal_temp_folder(&into.path);
        rustix::fs::renameat_with(from, name, into, &aside, RenameFlags::NOREPLACE)
            .map_err(Unswapped::Refused)?;
        let swap = Swap {
            placer: self,
            work,
            way,
            aside,
        };
        match rustix::fs::renameat_with(into, &swap.aside, into, target, RenameFlags::EXCHANGE) {
            Ok(()) => Ok(swap),
            Err(error) => {
                if swap.returned(&format!("It couldn't take the name ({error})")) {
                    Err(Unswapped::Refused(error))
                } else {
                    Err(Unswapped::Stranded)
                }
            }
        }
    }
}

impl Swap<'_> {
    pub(super) fn old_one(&self) -> Result<Fingerprint, Errno> {
        Fingerprint::read_at(self.way.into, &self.aside)
    }

    #[must_use]
    pub(super) fn settled(self) -> Swapped {
        let old_at = self.way.into.path_of(&self.aside);
        let target = self.way.target_path();
        match self.work.usable_trash(&target) {
            Ok(usable) => match trash::trashed_as(&old_at, &target, &usable) {
                Ok(old) => Swapped::Trashed(old),
                Err(why) => self.kept_old(&why),
            },
            Err(Untrashable::NoTrashHere(_)) => self.removed_for_good(),
            Err(why) => self.kept_old(&why),
        }
    }

    fn removed_for_good(&self) -> Swapped {
        match rustix::fs::unlinkat(self.way.into, &self.aside, AtFlags::empty()) {
            Ok(()) => note_replaced_for_good(self.work, &self.way.target_path()),
            Err(error) => {
                self.set_aside(
                    "the old file",
                    &format!(
                        "This place has no Trash and the old file couldn't be removed ({error})"
                    ),
                );
            }
        }
        Swapped::InPlace
    }

    fn kept_old(&self, why: &impl Display) -> Swapped {
        let refused = format!("The file it would replace can't go to the Trash ({why})");
        match self.swapped_back(&refused) {
            SwappedBack::Fully => {
                note_not_replaced(self.work, &self.way.target_path(), why);
                Swapped::NotReplaced
            }
            SwappedBack::NewStayed => Swapped::InPlace,
            SwappedBack::Partly => Swapped::NotReplaced,
        }
    }

    pub(super) fn undone(&self, because: &str) -> bool {
        matches!(self.swapped_back(because), SwappedBack::Fully)
    }

    fn swapped_back(&self, because: &str) -> SwappedBack {
        let into = self.way.into;
        match rustix::fs::renameat_with(
            into,
            &self.aside,
            into,
            self.way.target,
            RenameFlags::EXCHANGE,
        ) {
            Ok(()) if self.returned(because) => SwappedBack::Fully,
            Ok(()) => SwappedBack::Partly,
            Err(error) => {
                let old_at_its_name = self.set_aside(
                    "the old file",
                    &format!("{because}, and it couldn't be put back ({error})"),
                );
                if old_at_its_name {
                    SwappedBack::Partly
                } else {
                    SwappedBack::NewStayed
                }
            }
        }
    }

    fn returned(&self, because: &str) -> bool {
        match rustix::fs::renameat_with(
            self.way.into,
            &self.aside,
            self.way.from,
            self.way.name,
            RenameFlags::NOREPLACE,
        ) {
            Ok(()) => true,
            Err(error) => {
                self.set_aside(
                    "the new one",
                    &format!("{because}, and the new one couldn't go back ({error})"),
                );
                false
            }
        }
    }

    fn set_aside(&self, which: &str, because: &str) -> bool {
        let target = self.way.target_path();
        let visible = self.visible();
        let back_under_its_name = visible.as_ref().is_ok_and(|kept| kept == self.way.target);
        match visible {
            Ok(_) if back_under_its_name => self.work.problem(
                &target,
                ProblemCode::NotReplaced,
                format!("{because}, so {which} is back under its name"),
            ),
            Ok(kept) => self.work.problem(
                &target,
                ProblemCode::KeptBoth,
                format!(
                    "{because}, so {which} is kept as {}",
                    kept.to_string_lossy()
                ),
            ),
            Err(error) => self.work.problem(
                &target,
                ProblemCode::Failed,
                format!(
                    "{because}, so {which} is left at {} ({error})",
                    self.way.into.path_of(&self.aside).display()
                ),
            ),
        }
        back_under_its_name
    }

    fn visible(&self) -> Result<OsString, Errno> {
        let into = self.way.into;
        match rustix::fs::renameat_with(
            into,
            &self.aside,
            into,
            self.way.target,
            RenameFlags::NOREPLACE,
        ) {
            Ok(()) => Ok(self.way.target.to_os_string()),
            Err(Errno::EXIST) => self
                .placer
                .kept_both(into, &self.aside, into, self.way.target),
            Err(error) => Err(error),
        }
    }
}

fn replaceable(way: Way<'_>) -> Result<bool, Errno> {
    let ours = way.from.stat_of(way.name)?;
    let theirs = way.into.stat_of(way.target)?;
    Ok(!walking::is_folder(&ours) && !walking::is_folder(&theirs))
}

fn note_not_replaced(work: &Work, path: &Path, why: &impl Display) {
    work.problem(
        path,
        ProblemCode::NotReplaced,
        format!(
            "The file it would replace can't go to the Trash, so both were left as they were: {why}"
        ),
    );
}

fn put_back(work: &Work, old: &Trashed, because: &str) {
    let path = old.original.as_path();
    match trash::restored(old) {
        Ok(()) => work.problem(
            path,
            ProblemCode::NotReplaced,
            format!("{because}, so the old file is back under its name"),
        ),
        Err(why) => work.problem(
            path,
            ProblemCode::Failed,
            format!(
                "{because}, and the old file couldn't come back from the Trash ({why}); it is in {} as {}",
                old.trash.display(),
                old.name.display()
            ),
        ),
    }
}

fn note_replaced_for_good(work: &Work, path: &Path) {
    work.problem(
        path,
        ProblemCode::ReplacedForGood,
        "This place can't keep the old file, so it was replaced for good".into(),
    );
}

#[must_use]
pub(super) fn may_be_cut(marked: &OsStr) -> bool {
    marked.len() + LONGEST_CHAR_BYTES > LONGEST_NAME_BYTES
}

pub(super) fn made_under_free_name<Made>(
    folder: &Path,
    wanted: &OsStr,
    make: impl Fn(&Path) -> io::Result<Made>,
) -> io::Result<(PathBuf, Made)> {
    let mut number = 1;
    loop {
        let path = if number == 1 {
            folder.join(wanted)
        } else {
            folder.join(numbered(wanted, number))
        };
        match make(&path) {
            Ok(made) => return Ok((path, made)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

#[must_use]
pub(super) fn numbered(name: &OsStr, number: u32) -> OsString {
    let bytes = name.as_bytes();
    let number = format!(" {number}");
    let (stem, suffix) = bytes.split_at(suffix_at(bytes, number.len()));
    let room = LONGEST_NAME_BYTES - number.len() - suffix.len();
    let mut numbered = cut_to_fit(stem, room).to_vec();
    numbered.extend_from_slice(number.as_bytes());
    numbered.extend_from_slice(suffix);
    OsString::from_vec(numbered)
}

fn suffix_at(name: &[u8], number_bytes: usize) -> usize {
    let lower = name.to_ascii_lowercase();
    WHOLE_SUFFIXES
        .iter()
        .find(|suffix| lower.ends_with(suffix.as_bytes()) && lower.len() > suffix.len())
        .map(|suffix| name.len() - suffix.len())
        .or_else(|| {
            name.iter()
                .rposition(|byte| *byte == b'.')
                .filter(|at| *at > 0)
        })
        .filter(|at| name.len() - at + number_bytes < LONGEST_NAME_BYTES)
        .unwrap_or(name.len())
}

#[cfg(test)]
mod tests;
