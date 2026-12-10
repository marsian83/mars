use std::io;

use tokio::task;

use crate::units::MIB;

const GIB: u64 = 1024 * MIB;
const SMALLEST_SWAP_BYTES: u64 = 4 * GIB;
const FREE_LEFT_BYTES: u64 = 10 * GIB;
const MEMINFO_UNIT_BYTES: u64 = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwapFile {
    pub bytes: u64,
}

impl SwapFile {
    #[must_use]
    pub fn for_machine(ram_bytes: u64, free_bytes: u64) -> Option<Self> {
        let wanted = if ram_bytes < SMALLEST_SWAP_BYTES {
            ram_bytes
        } else {
            (ram_bytes / 2).max(SMALLEST_SWAP_BYTES)
        };
        let bytes = wanted / MIB * MIB;
        let room = free_bytes.checked_sub(FREE_LEFT_BYTES)?;
        (bytes > 0 && bytes <= room).then_some(Self { bytes })
    }
}

#[must_use]
pub fn ram_bytes(meminfo: &str) -> Option<u64> {
    let line = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?;
    let mut fields = line.split_whitespace();
    let amount: u64 = fields.next()?.parse().ok()?;
    match (fields.next(), fields.next()) {
        (Some("kB"), None) => amount.checked_mul(MEMINFO_UNIT_BYTES),
        _ => None,
    }
}

pub(crate) async fn free_bytes(mounted_at: &str) -> io::Result<u64> {
    let mounted_at = mounted_at.to_owned();
    let usage = task::spawn_blocking(move || rustix::fs::statvfs(mounted_at.as_str()))
        .await
        .expect("statvfs has no panicking path")?;
    Ok(usage.f_bavail.saturating_mul(usage.f_frsize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_the_memory_with_a_floor() {
        let file = SwapFile::for_machine(16 * GIB, 500 * GIB).unwrap();
        assert_eq!(file.bytes, 8 * GIB);
        let file = SwapFile::for_machine(6 * GIB, 500 * GIB).unwrap();
        assert_eq!(file.bytes, 4 * GIB);
    }

    #[test]
    fn all_the_memory_below_the_floor() {
        let file = SwapFile::for_machine(3 * GIB, 500 * GIB).unwrap();
        assert_eq!(file.bytes, 3 * GIB);
    }

    #[test]
    fn none_when_it_would_leave_under_ten_gib() {
        assert_eq!(SwapFile::for_machine(16 * GIB, 17 * GIB), None);
        assert!(SwapFile::for_machine(16 * GIB, 18 * GIB).is_some());
    }

    #[test]
    fn reads_memtotal_in_kibibytes() {
        let meminfo = "MemTotal:       16303912 kB\nMemFree:  100 kB\n";
        assert_eq!(ram_bytes(meminfo), Some(16_303_912 * 1024));
        assert_eq!(ram_bytes("MemTotal: 12 MB\n"), None);
        assert_eq!(ram_bytes("MemFree: 12 kB\n"), None);
    }
}
