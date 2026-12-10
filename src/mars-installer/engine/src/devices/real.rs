use std::fs::File;
use std::io;

use rustix::fs::FileType;
use rustix::fs::Mode;
use rustix::fs::OFlags;
use rustix::io::Errno;

use super::Devices;
use super::ExclusiveOpen;
use crate::scan::DeviceNumber;

pub struct RealDevices;

pub enum OpenRefused {
    Busy,
    NotThatDevice,
    Failed(io::Error),
}

pub fn open_exclusive(path: &str, expected: DeviceNumber) -> Result<File, OpenRefused> {
    let flags = OFlags::RDONLY | OFlags::EXCL | OFlags::CLOEXEC;
    let device = match rustix::fs::open(path, flags, Mode::empty()) {
        Ok(device) => File::from(device),
        Err(Errno::BUSY) => return Err(OpenRefused::Busy),
        Err(errno) => return Err(OpenRefused::Failed(errno.into())),
    };
    let status = rustix::fs::fstat(&device).map_err(|errno| OpenRefused::Failed(errno.into()))?;
    let is_block = FileType::from_raw_mode(status.st_mode) == FileType::BlockDevice;
    if is_block && DeviceNumber::of(status.st_rdev) == expected {
        Ok(device)
    } else {
        Err(OpenRefused::NotThatDevice)
    }
}

impl Devices for RealDevices {
    fn try_exclusive_open(&self, path: &str, expected: DeviceNumber) -> ExclusiveOpen {
        match open_exclusive(path, expected) {
            Ok(_) => ExclusiveOpen::Free,
            Err(OpenRefused::Busy) => ExclusiveOpen::Busy,
            Err(OpenRefused::NotThatDevice) => ExclusiveOpen::NotThatDevice,
            Err(OpenRefused::Failed(_)) => ExclusiveOpen::Unreadable,
        }
    }
}
