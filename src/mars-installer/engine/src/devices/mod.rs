#[cfg(feature = "test-support")]
mod fake;
mod real;

#[cfg(feature = "test-support")]
pub use fake::FakeDevices;
pub use real::OpenRefused;
pub use real::RealDevices;
pub use real::open_exclusive;

use crate::scan::DeviceNumber;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExclusiveOpen {
    Free,
    Busy,
    NotThatDevice,
    Unreadable,
}

pub trait Devices {
    fn try_exclusive_open(&self, path: &str, expected: DeviceNumber) -> ExclusiveOpen;
}
