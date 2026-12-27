use std::ffi::OsStr;
use std::os::fd::{AsFd, AsRawFd};

use rustix::fs::{Mode, OFlags, Stat};

const OWNER_ALL: u32 = 0o700;
const PERMISSION_BITS: u32 = 0o7777;

#[must_use]
pub fn unlocked_folder_named(folder: impl AsFd, name: &OsStr) -> bool {
    rustix::fs::openat(
        folder,
        name,
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .is_ok_and(unlocked)
}

#[must_use]
pub fn unlocked(folder: impl AsFd) -> bool {
    let owned_but_locked = |stat: &Stat| {
        stat.st_uid == rustix::process::geteuid().as_raw() && stat.st_mode & OWNER_ALL != OWNER_ALL
    };
    let Ok(before) = rustix::fs::fstat(&folder) else {
        return false;
    };
    if !owned_but_locked(&before) {
        return false;
    }
    let by_fd = format!("/proc/self/fd/{}", folder.as_fd().as_raw_fd());
    let mode = Mode::from_raw_mode((before.st_mode | OWNER_ALL) & PERMISSION_BITS);
    rustix::fs::chmod(by_fd, mode).is_ok()
        && rustix::fs::fstat(&folder).is_ok_and(|after| !owned_but_locked(&after))
}
