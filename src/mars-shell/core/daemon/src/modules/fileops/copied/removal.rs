use std::ffi::{OsStr, OsString};
use std::os::fd::OwnedFd;

use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags};
use rustix::io::Errno;

use super::super::job::{ItemError, ProblemCode};
use super::super::placing::Placer;
use super::super::walking::Folder;
use super::super::work::Work;
use super::entry::{Entry, Key};
use super::{Copied, Leftover};

pub(super) struct Removal<'work> {
    pub(super) copied: Copied,
    pub(super) placer: Placer,
    pub(super) work: &'work Work,
    pub(super) device: u64,
}

impl Removal<'_> {
    fn removed(&mut self, folder: &Folder, name: &OsStr) -> Result<Leftover, ItemError> {
        self.work.checkpoint()?;
        let Some(entry) = self.copied.found(folder, name)? else {
            return Ok(Leftover::Gone);
        };
        if entry.device != self.device {
            return Ok(Leftover::Stayed);
        }
        self.removed_entry(folder, name, &entry)
    }

    pub(super) fn removed_entry(
        &mut self,
        folder: &Folder,
        name: &OsStr,
        entry: &Entry,
    ) -> Result<Leftover, ItemError> {
        let key = self.copied.key(folder, name, entry);
        match self.copied.unchanged(&key, &entry.version) {
            None => return Ok(Leftover::Untouched),
            Some(false) => return Ok(Leftover::Stayed),
            Some(true) => {}
        }
        if !entry.is_folder() {
            return self.unlinked(folder, name, &key, entry);
        }
        let inside = match folder.child(name) {
            Ok(inside) => inside,
            Err(Errno::NOENT) => return Ok(Leftover::Gone),
            Err(error) => return Err(error.into()),
        };
        for child in inside.names()? {
            self.removed(&inside, &child)?;
        }
        left_by(rustix::fs::unlinkat(folder, name, AtFlags::REMOVEDIR))
    }

    fn unlinked(
        &mut self,
        folder: &Folder,
        name: &OsStr,
        key: &Key,
        checked: &Entry,
    ) -> Result<Leftover, ItemError> {
        let set_aside = SetAside {
            folder,
            name,
            aside: self.placer.aside_name(name),
        };
        self.work.journal_aside_folder(&folder.path);
        match rustix::fs::renameat_with(
            folder,
            name,
            folder,
            &set_aside.aside,
            RenameFlags::NOREPLACE,
        ) {
            Ok(()) => self.unlinked_aside(&set_aside, key, checked),
            Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
                self.unlinked_by_name(folder, name, key, checked)
            }
            Err(Errno::NOENT) => Ok(Leftover::Gone),
            Err(Errno::EXIST | Errno::NAMETOOLONG) => Ok(Leftover::Stayed),
            Err(error) => Err(error.into()),
        }
    }

    fn unlinked_aside(
        &mut self,
        set_aside: &SetAside<'_>,
        key: &Key,
        checked: &Entry,
    ) -> Result<Leftover, ItemError> {
        let &SetAside {
            folder, ref aside, ..
        } = set_aside;
        let inode = match opened(folder, aside) {
            Ok(inode) => inode,
            Err(error) => {
                let why = format!("It couldn't be checked again before it was removed ({error})");
                return Ok(self.put_back(set_aside, &why));
            }
        };
        let unchanged = self
            .copied
            .look_up(&inode, "", AtFlags::EMPTY_PATH)
            .is_ok_and(|now| self.copied.same_one(checked, &now));
        if !unchanged {
            return Ok(self.put_back(set_aside, "It changed while it was being removed from here"));
        }
        match rustix::fs::unlinkat(folder, aside, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => {}
            Err(error) => {
                self.put_back(
                    set_aside,
                    &format!("It couldn't be removed from here ({error})"),
                );
                return Err(error.into());
            }
        }
        self.copied.follow_other_names(&inode, key, checked);
        Ok(Leftover::Gone)
    }

    fn unlinked_by_name(
        &mut self,
        folder: &Folder,
        name: &OsStr,
        key: &Key,
        checked: &Entry,
    ) -> Result<Leftover, ItemError> {
        let inode = match opened(folder, name) {
            Ok(inode) => inode,
            Err(Errno::NOENT) => return Ok(Leftover::Gone),
            Err(error) => return Err(error.into()),
        };
        let leftover = left_by(rustix::fs::unlinkat(folder, name, AtFlags::empty()))?;
        self.copied.follow_other_names(&inode, key, checked);
        Ok(leftover)
    }

    fn put_back(&self, set_aside: &SetAside<'_>, why: &str) -> Leftover {
        let &SetAside {
            folder,
            name,
            ref aside,
        } = set_aside;
        let back =
            match rustix::fs::renameat_with(folder, aside, folder, name, RenameFlags::NOREPLACE) {
                Ok(()) => return Leftover::Stayed,
                Err(Errno::NOENT) => return Leftover::Gone,
                Err(Errno::EXIST) => self.placer.kept_both(folder, aside, folder, name),
                Err(error) => Err(error),
            };
        let (code, msg) = match back {
            Ok(kept) => (
                ProblemCode::KeptBoth,
                format!(
                    "{why}, and another file took its name; kept both, this one as {}",
                    kept.to_string_lossy()
                ),
            ),
            Err(error) => (
                ProblemCode::Failed,
                format!(
                    "{why}, and couldn't go back under its name; it is at {} ({error})",
                    folder.path_of(aside).display()
                ),
            ),
        };
        self.work.problem(&folder.path_of(name), code, msg);
        Leftover::Stayed
    }
}

struct SetAside<'folder> {
    folder: &'folder Folder,
    name: &'folder OsStr,
    aside: OsString,
}

fn opened(folder: &Folder, name: &OsStr) -> Result<OwnedFd, Errno> {
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    rustix::fs::openat(folder, name, flags, Mode::empty())
}

fn left_by(removal: Result<(), Errno>) -> Result<Leftover, ItemError> {
    match removal {
        Ok(()) | Err(Errno::NOENT) => Ok(Leftover::Gone),
        Err(Errno::NOTEMPTY) => Ok(Leftover::Stayed),
        Err(error) => Err(error.into()),
    }
}
