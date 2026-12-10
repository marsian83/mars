use std::io;
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::Mode;
use rustix::fs::OFlags;

pub fn open_target_for_writing(path: &Path) -> io::Result<OwnedFd> {
    open_target(path, OFlags::WRONLY)
}

pub fn open_target_for_reading(path: &Path) -> io::Result<OwnedFd> {
    open_target(path, OFlags::RDONLY)
}

fn open_target(path: &Path, access: OFlags) -> io::Result<OwnedFd> {
    let flags = access | OFlags::DIRECT | OFlags::EXCL | OFlags::CLOEXEC;
    Ok(rustix::fs::open(path, flags, Mode::empty())?)
}
