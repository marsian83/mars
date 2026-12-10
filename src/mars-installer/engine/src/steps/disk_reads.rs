use std::fs::File;
use std::io;
use std::io::Seek;
use std::io::SeekFrom;
use std::sync::Arc;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use rustix::fs::Advice;

use super::StepError;
use crate::plan::Fingerprint;
use crate::plan::FingerprintError;
use crate::plan::fingerprint_of;
use crate::scan::ScannedDisk;
use crate::scan::SystemView;
use crate::table;
use crate::table::PartitionTable;

pub trait DiskReads: Send + Sync {
    fn fingerprint(
        &self,
        disk: &ScannedDisk,
        system: &SystemView,
    ) -> Result<Fingerprint, FingerprintError>;
    fn table(&self, path: &str) -> io::Result<PartitionTable>;
}

pub struct RealDiskReads;

impl DiskReads for RealDiskReads {
    fn fingerprint(
        &self,
        disk: &ScannedDisk,
        system: &SystemView,
    ) -> Result<Fingerprint, FingerprintError> {
        fingerprint_of(disk, system)
    }

    fn table(&self, path: &str) -> io::Result<PartitionTable> {
        let mut device = File::open(path)?;
        let sector = u64::from(rustix::fs::ioctl_blksszget(&device)?);
        let size = device.seek(SeekFrom::End(0))?;
        rustix::fs::fadvise(&device, 0, None, Advice::DontNeed)?;
        table::read_table(&mut device, sector, size)
    }
}

pub(crate) async fn fingerprint_now(
    disks: &Arc<dyn DiskReads>,
    disk: &ScannedDisk,
    system: &SystemView,
) -> Result<Fingerprint, StepError> {
    let reads = Arc::clone(disks);
    let disk = disk.clone();
    let system = system.clone();
    let fingerprint = tokio::task::spawn_blocking(move || reads.fingerprint(&disk, &system))
        .await
        .map_err(|_| StepError::new(ErrorCode::Cancelled, DiskEffect::Untouched))?;
    fingerprint.map_err(|error| {
        let code = match &error {
            FingerprintError::NotThatDevice { .. } | FingerprintError::Busy { .. } => {
                ErrorCode::DiskChanged
            }
            FingerprintError::Read { .. } => ErrorCode::ToolFailed,
        };
        StepError::new(code, DiskEffect::Untouched)
            .because(FailureReason::ScanFailed)
            .with_line(error.to_string())
    })
}

pub(crate) async fn table_now(
    disks: &Arc<dyn DiskReads>,
    path: &str,
    effect_if_unreadable: &DiskEffect,
) -> Result<PartitionTable, StepError> {
    let reads = Arc::clone(disks);
    let owned_path = path.to_owned();
    let table = tokio::task::spawn_blocking(move || reads.table(&owned_path))
        .await
        .map_err(|_| StepError::new(ErrorCode::Cancelled, effect_if_unreadable.clone()))?;
    table.map_err(|error| {
        StepError::new(ErrorCode::VerifyFailed, effect_if_unreadable.clone())
            .because(FailureReason::ScanFailed)
            .with_line(format!("{path}: {error}"))
    })
}
