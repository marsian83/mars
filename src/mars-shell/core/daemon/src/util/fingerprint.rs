use std::fmt;
use std::os::fd::AsFd;
use std::path::Path;

use rustix::fs::{AtFlags, CWD, FileType, Statx, StatxFlags, StatxTimestamp};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};

const WANTED: StatxFlags = StatxFlags::BASIC_STATS.union(StatxFlags::BTIME);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemId {
    pub device: u64,
    pub inode: u64,
    #[serde(default)]
    pub born: Option<(i64, u32)>,
}

impl ItemId {
    #[must_use]
    pub fn is_still(self, later: ItemId) -> bool {
        self == later
            || (self.inode == later.inode && self.born.is_some() && self.born == later.born)
    }

    #[must_use]
    pub fn is_surely(self, later: ItemId) -> bool {
        self.born.is_some() && self == later
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Fingerprint {
    device: u64,
    inode: u64,
    born: Option<(i64, u32)>,
    size: u64,
    modified: (i64, u32),
    changed: (i64, u32),
    folder: bool,
}

impl Fingerprint {
    pub fn read(path: &Path) -> Result<Fingerprint, Errno> {
        Fingerprint::read_at(CWD, path)
    }

    pub fn read_at(folder: impl AsFd, name: impl AsRef<Path>) -> Result<Fingerprint, Errno> {
        rustix::fs::statx(folder, name.as_ref(), AtFlags::SYMLINK_NOFOLLOW, WANTED)
            .map(|found| Fingerprint::of(&found))
    }

    pub fn read_through_links(path: &Path) -> Result<Fingerprint, Errno> {
        rustix::fs::statx(CWD, path, AtFlags::empty(), WANTED).map(|found| Fingerprint::of(&found))
    }

    pub fn of_open(file: impl AsFd) -> Result<Fingerprint, Errno> {
        rustix::fs::statx(file, "", AtFlags::EMPTY_PATH, WANTED)
            .map(|found| Fingerprint::of(&found))
    }

    fn of(found: &Statx) -> Fingerprint {
        let knows_birth = StatxFlags::from_bits_retain(found.stx_mask).contains(StatxFlags::BTIME);
        Fingerprint {
            device: rustix::fs::makedev(found.stx_dev_major, found.stx_dev_minor),
            inode: found.stx_ino,
            born: knows_birth.then(|| moment(found.stx_btime)),
            size: found.stx_size,
            modified: moment(found.stx_mtime),
            changed: moment(found.stx_ctime),
            folder: FileType::from_raw_mode(u32::from(found.stx_mode)) == FileType::Directory,
        }
    }

    #[must_use]
    pub fn item(&self) -> ItemId {
        ItemId {
            device: self.device,
            inode: self.inode,
            born: self.born,
        }
    }

    #[must_use]
    pub fn same_item(&self, other: &Fingerprint) -> bool {
        self.item() == other.item()
    }

    #[must_use]
    pub fn unchanged(&self, other: &Fingerprint) -> bool {
        self.same_item(other) && self.looks_like(other)
    }

    #[must_use]
    pub fn looks_like(&self, other: &Fingerprint) -> bool {
        self.folder == other.folder && self.size == other.size && self.modified == other.modified
    }

    #[must_use]
    pub fn untouched(&self, other: &Fingerprint) -> bool {
        self.unchanged(other) && self.changed == other.changed
    }

    #[must_use]
    pub fn is_folder(&self) -> bool {
        self.folder
    }

    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (born_s, born_ns) = self.born.unwrap_or_default();
        let (modified_s, modified_ns) = self.modified;
        write!(
            out,
            "{}-{}-{born_s}.{born_ns}-{}-{modified_s}.{modified_ns}",
            self.device, self.inode, self.size
        )
    }
}

fn moment(stamp: StatxTimestamp) -> (i64, u32) {
    (stamp.tv_sec, stamp.tv_nsec)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_birth_time_tells_an_item_from_the_next_one_with_its_inode() {
        let item = |born| ItemId {
            device: 1,
            inode: 2,
            born,
        };
        let first = item(Some((10, 5)));
        assert!(first.is_surely(first));
        assert!(!first.is_surely(item(Some((11, 5)))));
        assert!(!item(None).is_surely(item(None)));
    }
}
