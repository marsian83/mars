use std::ffi::OsStr;
use std::os::fd::{AsFd, OwnedFd};
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, Stat, StatxFlags};
use rustix::io::Errno;

use super::super::files::trash::MountTable;
use super::job::ItemError;
use super::mounts::{self, MountKind};
use super::placing::Placer;
use super::undo::MergedFolder;
use super::walking::Folder;
use super::work::Work;

mod entry;
mod removal;

use entry::{Entry, Key, Moment, Version};
use removal::Removal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leftover {
    Gone,
    Untouched,
    Stayed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Matching {
    ByIdentity,
    ByPlace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lookup {
    Cached,
    FromTheSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Source {
    pub matching: Matching,
    pub lookup: Lookup,
}

impl Source {
    #[must_use]
    pub(super) fn on(table: &MountTable, folder: &Path) -> Source {
        let matching = if mounts::keeps_inode_identity(table, folder) {
            Matching::ByIdentity
        } else {
            Matching::ByPlace
        };
        let lookup = if MountKind::within(table, folder).may_stall() {
            Lookup::FromTheSource
        } else {
            Lookup::Cached
        };
        Source { matching, lookup }
    }
}

#[derive(Debug)]
pub(super) struct Copied {
    source: Source,
    item: PathBuf,
    merged: Vec<MergedFolder>,
    landed: Vec<(Key, Version)>,
    staying: Vec<Key>,
}

impl Copied {
    #[must_use]
    pub(super) fn new(source: Source, item: &Path, scanned_entries: usize) -> Copied {
        Copied {
            source,
            item: item.to_path_buf(),
            merged: Vec::new(),
            landed: Vec::with_capacity(scanned_entries),
            staying: Vec::new(),
        }
    }

    pub(super) fn note(&mut self, folder: &Folder, name: &OsStr, source: &Stat, whole: bool) {
        let entry = Entry::of(source);
        let key = self.key(folder, name, &entry);
        if whole {
            self.landed.push((key, entry.version));
        } else if !entry.is_folder() && entry.has_other_names {
            self.staying.push(key);
        }
    }

    pub(super) fn note_merged(&mut self, folder: MergedFolder) {
        self.merged.push(folder);
    }

    #[must_use]
    pub(super) fn merged_taken(&mut self) -> Vec<MergedFolder> {
        std::mem::take(&mut self.merged)
    }

    pub(super) fn remove_from(
        mut self,
        folder: &Folder,
        name: &OsStr,
        work: &Work,
    ) -> Result<Leftover, ItemError> {
        self.landed
            .sort_unstable_by(|(one, _), (other, _)| one.cmp(other));
        self.staying.sort_unstable();
        work.checkpoint()?;
        let Some(top) = self.found(folder, name)? else {
            return Ok(Leftover::Gone);
        };
        let mut removal = Removal {
            device: top.device,
            copied: self,
            placer: Placer::new(work.id, MountKind::Local),
            work,
        };
        match removal.removed_entry(folder, name, &top)? {
            Leftover::Untouched if !removal.copied.landed.is_empty() => Ok(Leftover::Stayed),
            leftover => Ok(leftover),
        }
    }

    fn found(&self, folder: &Folder, name: &OsStr) -> Result<Option<Entry>, ItemError> {
        match self.look_up(folder, name, AtFlags::empty()) {
            Ok(entry) => Ok(Some(entry)),
            Err(Errno::NOENT) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn same_one(&self, before: &Entry, after: &Entry) -> bool {
        let same_inode = self.source.matching == Matching::ByPlace
            || (before.device, before.inode) == (after.device, after.inode);
        same_inode && before.version.still(&after.version, false)
    }

    fn follow_other_names(&mut self, inode: &OwnedFd, key: &Key, removed: &Entry) {
        if self.checks_changed()
            && removed.has_other_names
            && let Ok(after) = self.look_up(inode, "", AtFlags::EMPTY_PATH)
        {
            self.expect_changed(key, after.version.changed());
        }
    }

    fn expect_changed(&mut self, key: &Key, changed: Moment) {
        let first = self.landed.partition_point(|(landed, _)| landed < key);
        for (_, version) in self.landed[first..]
            .iter_mut()
            .take_while(|(landed, _)| landed == key)
        {
            version.set_changed(changed);
        }
    }

    fn unchanged(&self, key: &Key, now: &Version) -> Option<bool> {
        if self.staying.binary_search(key).is_ok() {
            return None;
        }
        let first = self.landed.partition_point(|(landed, _)| landed < key);
        let mut versions = self.landed[first..]
            .iter()
            .take_while(|(landed, _)| landed == key)
            .peekable();
        versions.peek()?;
        let checks_changed = self.checks_changed();
        Some(versions.all(|(_, landed)| landed.still(now, checks_changed)))
    }

    fn checks_changed(&self) -> bool {
        self.source.matching == Matching::ByIdentity
    }

    fn look_up<P: rustix::path::Arg>(
        &self,
        at: impl AsFd,
        name: P,
        flags: AtFlags,
    ) -> Result<Entry, Errno> {
        let sync = match self.source.lookup {
            Lookup::Cached => AtFlags::empty(),
            Lookup::FromTheSource => AtFlags::STATX_FORCE_SYNC,
        };
        let looked = rustix::fs::statx(
            at,
            name,
            flags | sync | AtFlags::SYMLINK_NOFOLLOW,
            StatxFlags::BASIC_STATS,
        )?;
        Ok(Entry::looked_up(&looked))
    }

    fn key(&self, folder: &Folder, name: &OsStr, entry: &Entry) -> Key {
        match self.source.matching {
            Matching::ByIdentity => Key::Inode {
                device: entry.device,
                inode: entry.inode,
            },
            Matching::ByPlace => {
                let path = folder.path_of(name);
                Key::Place(path.strip_prefix(&self.item).unwrap_or(&path).into())
            }
        }
    }
}
