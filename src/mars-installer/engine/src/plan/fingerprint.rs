use std::fs;
use std::io;
use std::io::Seek;
use std::io::SeekFrom;

use rustix::fs::Advice;
use rustix::io::Errno;
use serde::Serialize;

use crate::devices::OpenRefused;
use crate::devices::open_exclusive;
use crate::scan::DeviceNumber;
use crate::scan::ScannedDisk;
use crate::scan::SystemView;
use crate::table;
use crate::table::TableKind;
use crate::units;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fingerprint {
    pub device_number: DeviceNumber,
    pub disk_seq: u64,
    pub size_bytes: u64,
    pub logical_sector_bytes: u64,
    pub physical_sector_bytes: u64,
    pub table: TableSeen,
    pub table_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TableSeen {
    Gpt {
        partitions: Vec<PartitionExtent>,
    },
    Mbr {
        primaries: Vec<PartitionExtent>,
        extended: Vec<u32>,
    },
    DamagedGpt,
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct PartitionExtent {
    pub number: u32,
    pub start_bytes: u64,
    pub size_bytes: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum FingerprintError {
    #[error("{path} is no longer the disk that was scanned")]
    NotThatDevice { path: String },
    #[error("{path} is in use")]
    Busy { path: String },
    #[error("reading {path}: {source}")]
    Read { path: String, source: io::Error },
}

pub fn fingerprint_of(
    disk: &ScannedDisk,
    system: &SystemView,
) -> Result<Fingerprint, FingerprintError> {
    let path = disk.view.path.clone();
    let read_error = |source| FingerprintError::Read {
        path: path.clone(),
        source,
    };
    let errno_error = |errno: Errno| read_error(errno.into());
    let mut device = match open_exclusive(&path, disk.device_number) {
        Ok(device) => device,
        Err(OpenRefused::Busy) => return Err(FingerprintError::Busy { path }),
        Err(OpenRefused::NotThatDevice) => return Err(FingerprintError::NotThatDevice { path }),
        Err(OpenRefused::Failed(source)) => return Err(read_error(source)),
    };
    let device_number = disk.device_number;
    let disk_seq = disk_seq_of(system, device_number).map_err(read_error)?;
    let logical = u64::from(rustix::fs::ioctl_blksszget(&device).map_err(errno_error)?);
    let physical = u64::from(rustix::fs::ioctl_blkpbszget(&device).map_err(errno_error)?);
    let size_bytes = device.seek(SeekFrom::End(0)).map_err(read_error)?;
    rustix::fs::fadvise(&device, 0, None, Advice::DontNeed).map_err(errno_error)?;
    let table = table::read_table(&mut device, logical, size_bytes).map_err(read_error)?;
    Ok(Fingerprint {
        device_number,
        disk_seq,
        size_bytes,
        logical_sector_bytes: logical,
        physical_sector_bytes: physical,
        table: table_seen(&table.kind, logical),
        table_sha256: units::hex(&table.sha256),
    })
}

fn disk_seq_of(system: &SystemView, device: DeviceNumber) -> io::Result<u64> {
    let path = system.sys.join(format!("dev/block/{device}/diskseq"));
    fs::read_to_string(path)?
        .trim()
        .parse()
        .map_err(io::Error::other)
}

fn table_seen(kind: &TableKind, sector_bytes: u64) -> TableSeen {
    match kind {
        TableKind::Gpt(gpt) => TableSeen::Gpt {
            partitions: gpt
                .entries
                .iter()
                .map(|entry| PartitionExtent {
                    number: entry.number,
                    start_bytes: entry.first_lba * sector_bytes,
                    size_bytes: (entry.last_lba - entry.first_lba + 1) * sector_bytes,
                })
                .collect(),
        },
        TableKind::Mbr(entries) => TableSeen::Mbr {
            primaries: entries
                .iter()
                .filter(|entry| !entry.is_extended())
                .map(|entry| PartitionExtent {
                    number: entry.number,
                    start_bytes: entry.first_lba * sector_bytes,
                    size_bytes: entry.sectors * sector_bytes,
                })
                .collect(),
            extended: entries
                .iter()
                .filter(|entry| entry.is_extended())
                .map(|entry| entry.number)
                .collect(),
        },
        TableKind::DamagedGpt(_) => TableSeen::DamagedGpt,
        TableKind::Nothing => TableSeen::Nothing,
    }
}
