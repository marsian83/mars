use std::ffi::OsStr;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use rustix::fs::{AtFlags, Dir, Mode, OFlags, ResolveFlags};
use rustix::io::Errno;

use super::Left;
use crate::util::own_folders::{unlocked, unlocked_folder_named};

const SAY_WHAT_THE_FOLDER_IS: [&[u8]; 2] = [b"CACHEDIR.TAG", b"pyvenv.cfg"];
const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const NEVER_OUT: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_SYMLINKS)
    .union(ResolveFlags::NO_XDEV);

pub(super) fn opened(parent: &OwnedFd, name: &OsStr) -> Result<OwnedFd, Errno> {
    unlocking(parent, name, || {
        rustix::fs::openat(parent, name, FOLDER, Mode::empty())
    })
}

fn opened_inside(folder: &OwnedFd, name: &OsStr) -> Result<OwnedFd, Errno> {
    unlocking(folder, name, || {
        rustix::fs::openat2(folder, name, FOLDER, Mode::empty(), NEVER_OUT)
    })
}

fn unlocking(
    folder: &OwnedFd,
    name: &OsStr,
    open: impl Fn() -> Result<OwnedFd, Errno>,
) -> Result<OwnedFd, Errno> {
    match open() {
        Err(Errno::ACCESS) if unlocked_folder_named(folder, name) => open(),
        opened => opened,
    }
}

pub(super) fn removed(folder: &OwnedFd, name: &OsStr, inside: &OwnedFd) -> Left {
    let mut left = emptied(inside);
    if left.is_nothing()
        && let Err(error) = rustix::fs::unlinkat(folder, name, AtFlags::REMOVEDIR)
    {
        left.note(folder, name, error);
    }
    left
}

#[must_use]
pub(super) fn emptied(folder: &OwnedFd) -> Left {
    let mut left = Left::default();
    match rustix::fs::fstat(folder) {
        Ok(stat) => empty(folder, stat.st_dev, &mut left),
        Err(_) => left.failed += 1,
    }
    left
}

fn empty(folder: &OwnedFd, device: u64, left: &mut Left) {
    let _was_locked = unlocked(folder);
    let Ok(names) = Dir::read_from(folder) else {
        left.failed += 1;
        return;
    };
    let names = names
        .map_while(Result::ok)
        .map(|entry| entry.file_name().to_owned());
    let mut names: Vec<_> = names
        .filter(|name| !matches!(name.to_bytes(), b"." | b".."))
        .collect();
    names.sort_by_key(|name| SAY_WHAT_THE_FOLDER_IS.contains(&name.to_bytes()));
    for name in names {
        let name = OsStr::from_bytes(name.to_bytes());
        match rustix::fs::unlinkat(folder, name, AtFlags::empty()) {
            Ok(()) | Err(Errno::NOENT) => {}
            Err(Errno::ISDIR) => empty_and_remove(folder, name, device, left),
            Err(error) => left.note(folder, name, error),
        }
    }
}

fn empty_and_remove(folder: &OwnedFd, name: &OsStr, device: u64, left: &mut Left) {
    let inside = match opened_inside(folder, name) {
        Ok(inside) => inside,
        Err(Errno::NOENT) => return,
        Err(error) => return left.note(folder, name, error),
    };
    if !rustix::fs::fstat(&inside).is_ok_and(|stat| stat.st_dev == device) {
        left.failed += 1;
        return;
    }
    let before = *left;
    empty(&inside, device, left);
    if *left != before {
        return;
    }
    if let Err(error) = rustix::fs::unlinkat(folder, name, AtFlags::REMOVEDIR)
        && error != Errno::NOENT
    {
        left.note(folder, name, error);
    }
}

impl Left {
    fn note(&mut self, folder: impl AsFd, name: impl AsRef<Path>, error: Errno) {
        let me = rustix::process::geteuid().as_raw();
        let stat = rustix::fs::statat(folder, name.as_ref(), AtFlags::SYMLINK_NOFOLLOW);
        if stat.is_ok_and(|stat| stat.st_uid != me) {
            self.of_others += 1;
        } else {
            log::info!("storage: something stays: {error}");
            self.failed += 1;
        }
    }
}
