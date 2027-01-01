use std::io;
use std::path::Path;

use rustix::fs::StatVfs;

const SYSTEM: &str = "/";

#[must_use]
pub fn is_disk_full(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiskSpace {
    pub total: u64,
    pub free: u64,
}

impl DiskSpace {
    pub fn of(path: &Path) -> io::Result<DiskSpace> {
        rustix::fs::statvfs(path)
            .map(|stats| DiskSpace::from(&stats))
            .map_err(io::Error::from)
    }

    #[must_use]
    pub fn of_the_system() -> DiskSpace {
        DiskSpace::of(Path::new(SYSTEM)).unwrap_or_default()
    }

    #[must_use]
    pub fn used(self) -> u64 {
        self.total.saturating_sub(self.free)
    }
}

impl From<&StatVfs> for DiskSpace {
    fn from(stats: &StatVfs) -> DiskSpace {
        DiskSpace {
            total: stats.f_blocks.saturating_mul(stats.f_frsize),
            free: stats.f_bavail.saturating_mul(stats.f_frsize),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_system_keeps_back_counts_as_used() {
        const BLOCK: u64 = 4096;
        let mut stats = rustix::fs::statvfs(SYSTEM).unwrap();
        stats.f_frsize = BLOCK;
        stats.f_blocks = 1000;
        stats.f_bfree = 600;
        stats.f_bavail = 550;
        let disk = DiskSpace::from(&stats);
        assert_eq!(disk.used(), 450 * BLOCK);
        assert_eq!(disk.used() + disk.free, disk.total);
    }
}
