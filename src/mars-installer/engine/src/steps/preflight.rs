use std::io;
use std::sync::Arc;
use std::time::Duration;

use mars_efi::FirmwareSnapshot;
use mars_efi::Variable;
use mars_efi::VariableName;
use mars_efi::VariableStore;
use mars_install_proto::Availability;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::InstallKind;
use mars_install_proto::Plan;
use tokio::time;

use super::Inhibitor;
use super::StepContext;
use super::StepError;
use super::disk_ledger::DiskLedger;
use super::disk_reads::fingerprint_now;
use super::tool;
use crate::devices::Devices;
use crate::journal::InstallId;
use crate::journal::NvramRecord;
use crate::plan::ChosenDisk;
use crate::plan::digest_of;
use crate::plan::plan_whole_disk;
use crate::runner::BLOCKDEV;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::scan;
use crate::scan::ScannedDisk;
use crate::table::GptEntry;

const BLOCKDEV_TIMEOUT: Duration = Duration::from_secs(10);
const LOGIND_TIMEOUT: Duration = Duration::from_secs(25);
const NVRAM_TIMEOUT: Duration = Duration::from_mins(1);
const TEST_VARIABLE: &str = "MarsInstallTest";
const TEST_VALUE: &[u8] = b"mars";

pub struct ConfirmedWholeDisk {
    disk: ScannedDisk,
}

pub struct Prepared {
    pub target: ConfirmedWholeDisk,
    pub install_id: InstallId,
    pub firmware: FirmwareSnapshot,
    pub(super) inhibitor: Option<Inhibitor>,
    pub record: Option<NvramRecord>,
    pub kept: Vec<GptEntry>,
    pub ledger: DiskLedger,
}

#[derive(Debug, thiserror::Error)]
pub enum NvramTestFailed {
    #[error("writing a test variable: {0}")]
    Write(io::Error),
    #[error("reading the test variable back: {0}")]
    Read(io::Error),
    #[error("the test variable read back different")]
    Differs,
    #[error("deleting the test variable: {0}")]
    Delete(io::Error),
}

impl Prepared {
    pub fn let_shutdown_through(&mut self) {
        self.inhibitor = None;
    }
}

impl ConfirmedWholeDisk {
    pub(super) fn of(disk: ScannedDisk) -> Self {
        Self { disk }
    }

    #[must_use]
    pub fn disk(&self) -> &ScannedDisk {
        &self.disk
    }
}

pub async fn preflight<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    chosen: &ChosenDisk,
) -> Result<Prepared, StepError> {
    if plan.body.beside.is_some() {
        return Err(untouched(ErrorCode::DiskChanged).because(FailureReason::NotThisPlan));
    }
    let disk = still_the_planned_disk(ctx, plan, chosen).await?;
    let inhibitor = hold_inhibitor(ctx).await?;
    let firmware = snapshot_now(&ctx.efivars).await?;
    for device in writable_devices(&disk) {
        let call = ToolCall::write(BLOCKDEV, &["--setrw", device], BLOCKDEV_TIMEOUT);
        tool::succeeded(&ctx.runner, &call, &DiskEffect::Untouched).await?;
    }
    Ok(Prepared {
        target: ConfirmedWholeDisk { disk },
        install_id: InstallId::random(),
        firmware,
        inhibitor: Some(inhibitor),
        record: None,
        kept: Vec::new(),
        ledger: DiskLedger::new(InstallKind::WholeDisk),
    })
}

pub(super) async fn hold_inhibitor<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
) -> Result<Inhibitor, StepError> {
    time::timeout(LOGIND_TIMEOUT, ctx.logind.hold_off_sleep_and_shutdown())
        .await
        .map_err(|_| untouched(ErrorCode::ToolFailed).with_line("logind did not answer"))?
        .map_err(|refused| untouched(ErrorCode::ToolFailed).with_line(refused.to_string()))
}

pub(super) async fn make_writable<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    device: &str,
) -> Result<(), StepError> {
    let call = ToolCall::write(BLOCKDEV, &["--setrw", device], BLOCKDEV_TIMEOUT);
    tool::succeeded(&ctx.runner, &call, &DiskEffect::Untouched).await?;
    Ok(())
}

pub async fn still_the_planned_disk<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    plan: &Plan,
    chosen: &ChosenDisk,
) -> Result<ScannedDisk, StepError> {
    let scan = scan::scan(&ctx.runner, &ctx.devices, &ctx.system)
        .await
        .map_err(|error| {
            untouched(ErrorCode::ToolFailed)
                .because(FailureReason::ScanFailed)
                .with_line(error.to_string())
        })?;
    let disk = scan
        .disk(&chosen.id)
        .filter(|scanned| scanned.view.sequence == Some(chosen.sequence))
        .filter(|scanned| scanned.view.path == plan.body.path)
        .cloned()
        .ok_or_else(|| untouched(ErrorCode::DiskChanged).because(FailureReason::DiskGone))?;
    if let Availability::Refused { why } = &disk.view.whole {
        return Err(untouched(ErrorCode::DiskChanged).with_line(format!("{why:?}")));
    }
    let fingerprint = fingerprint_now(&ctx.disks, &disk, &ctx.system).await?;
    plan_whole_disk(&disk, &fingerprint, plan.body.encrypt)
        .map_err(|error| untouched(ErrorCode::DiskChanged).with_line(error.to_string()))?;
    if digest_of(&plan.body, &fingerprint) != plan.digest {
        return Err(untouched(ErrorCode::DiskChanged).because(FailureReason::TableChanged));
    }
    Ok(disk)
}

pub async fn snapshot_now(efivars: &Arc<dyn VariableStore>) -> Result<FirmwareSnapshot, StepError> {
    let store = Arc::clone(efivars);
    let reading = tokio::task::spawn_blocking(move || FirmwareSnapshot::take(&*store));
    time::timeout(NVRAM_TIMEOUT, reading)
        .await
        .map_err(|_| {
            untouched(ErrorCode::FirmwareRefused).with_line("the firmware did not answer")
        })?
        .map_err(|_| StepError::new(ErrorCode::Cancelled, DiskEffect::Untouched))?
        .map_err(|error| untouched(ErrorCode::FirmwareRefused).with_line(error.to_string()))
}

pub fn nvram_writes_work(store: &dyn VariableStore) -> Result<(), NvramTestFailed> {
    let name = VariableName::mars(TEST_VARIABLE);
    let written = Variable::stored(TEST_VALUE.to_vec());
    store
        .write(&name, &written)
        .map_err(NvramTestFailed::Write)?;
    let read_back = store.read(&name).map_err(NvramTestFailed::Read)?;
    store.delete(&name).map_err(NvramTestFailed::Delete)?;
    if read_back.as_ref() != Some(&written) {
        return Err(NvramTestFailed::Differs);
    }
    match store.read(&name).map_err(NvramTestFailed::Read)? {
        None => Ok(()),
        Some(_) => Err(NvramTestFailed::Delete(io::Error::other(
            "it is still there",
        ))),
    }
}

fn writable_devices(disk: &ScannedDisk) -> Vec<&str> {
    let partitions = disk
        .view
        .partitions
        .iter()
        .map(|partition| partition.path.as_str());
    [disk.view.path.as_str()]
        .into_iter()
        .chain(partitions)
        .collect()
}

pub(super) fn untouched(code: ErrorCode) -> StepError {
    StepError::new(code, DiskEffect::Untouched)
}
