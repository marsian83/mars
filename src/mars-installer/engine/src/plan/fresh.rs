use mars_install_proto::DiskId;
use mars_install_proto::Plan;

use super::FingerprintError;
use super::PlanError;
use super::fingerprint_of;
use super::plan_whole_disk;
use crate::devices::Devices;
use crate::runner::Runner;
use crate::scan;
use crate::scan::ScanError;
use crate::scan::SystemView;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenDisk {
    pub id: DiskId,
    pub sequence: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum FreshPlanError {
    #[error(transparent)]
    Scan(#[from] ScanError),
    #[error("disk {} is gone or was replugged", .0.0)]
    DiskGone(DiskId),
    #[error(transparent)]
    Fingerprint(#[from] FingerprintError),
    #[error(transparent)]
    Plan(#[from] PlanError),
    #[error("reading the disk was interrupted")]
    Interrupted,
}

pub async fn plan_whole_disk_now<R: Runner, D: Devices>(
    runner: &R,
    devices: &D,
    system: &SystemView,
    chosen: &ChosenDisk,
    encrypt: bool,
) -> Result<Plan, FreshPlanError> {
    let scan = scan::scan(runner, devices, system).await?;
    let scanned = scan
        .disk(&chosen.id)
        .filter(|scanned| scanned.view.sequence == Some(chosen.sequence))
        .cloned()
        .ok_or_else(|| FreshPlanError::DiskGone(chosen.id.clone()))?;
    let reading = (scanned.clone(), system.clone());
    let fingerprint = tokio::task::spawn_blocking(move || fingerprint_of(&reading.0, &reading.1))
        .await
        .map_err(|_| FreshPlanError::Interrupted)??;
    Ok(plan_whole_disk(&scanned, &fingerprint, encrypt)?)
}
