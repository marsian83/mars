use std::path::Path;

use rustix::fs::{FileType, Stat, Statx, StatxTimestamp};

use super::super::walking;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Key {
    Inode { device: u64, inode: u64 },
    Place(Box<Path>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Moment {
    seconds: i64,
    nanos: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Version {
    size: u64,
    modified_seconds: i64,
    changed_seconds: i64,
    modified_nanos: u32,
    changed_nanos: u32,
    kind: FileType,
}

impl Version {
    pub(super) fn still(&self, now: &Version, checks_changed: bool) -> bool {
        if self.kind != now.kind {
            return false;
        }
        if self.kind == FileType::Directory {
            return true;
        }
        self.size == now.size
            && self.modified() == now.modified()
            && (!checks_changed || self.changed() == now.changed())
    }

    fn modified(&self) -> Moment {
        Moment {
            seconds: self.modified_seconds,
            nanos: self.modified_nanos,
        }
    }

    pub(super) fn changed(&self) -> Moment {
        Moment {
            seconds: self.changed_seconds,
            nanos: self.changed_nanos,
        }
    }

    pub(super) fn set_changed(&mut self, changed: Moment) {
        self.changed_seconds = changed.seconds;
        self.changed_nanos = changed.nanos;
    }

    fn of(size: u64, modified: Moment, changed: Moment, kind: FileType) -> Version {
        Version {
            size,
            modified_seconds: modified.seconds,
            changed_seconds: changed.seconds,
            modified_nanos: modified.nanos,
            changed_nanos: changed.nanos,
            kind,
        }
    }
}

pub(super) struct Entry {
    pub(super) device: u64,
    pub(super) inode: u64,
    pub(super) has_other_names: bool,
    pub(super) version: Version,
}

impl Entry {
    pub(super) fn of(stat: &Stat) -> Entry {
        Entry {
            device: stat.st_dev,
            inode: stat.st_ino,
            has_other_names: stat.st_nlink > 1,
            version: Version::of(
                walking::size_of(stat),
                moment(stat.st_mtime, stat.st_mtime_nsec),
                moment(stat.st_ctime, stat.st_ctime_nsec),
                walking::file_type(stat),
            ),
        }
    }

    pub(super) fn looked_up(looked: &Statx) -> Entry {
        Entry {
            device: rustix::fs::makedev(looked.stx_dev_major, looked.stx_dev_minor),
            inode: looked.stx_ino,
            has_other_names: looked.stx_nlink > 1,
            version: Version::of(
                looked.stx_size,
                looked_moment(looked.stx_mtime),
                looked_moment(looked.stx_ctime),
                FileType::from_raw_mode(u32::from(looked.stx_mode)),
            ),
        }
    }

    pub(super) fn is_folder(&self) -> bool {
        self.version.kind == FileType::Directory
    }
}

fn moment(seconds: i64, nanoseconds: u64) -> Moment {
    Moment {
        seconds,
        nanos: u32::try_from(nanoseconds).unwrap_or(u32::MAX),
    }
}

fn looked_moment(timestamp: StatxTimestamp) -> Moment {
    Moment {
        seconds: timestamp.tv_sec,
        nanos: timestamp.tv_nsec,
    }
}
