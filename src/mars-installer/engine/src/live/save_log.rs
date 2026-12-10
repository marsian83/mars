use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use mars_install_proto::DiskEffect;
use mars_install_proto::DiskId;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::LogTarget;
use mars_install_proto::Machine;
use rustix::fs::OFlags;
use tokio::io::AsyncWriteExt;

use super::live_steps::LiveContext;
use super::live_steps::LiveSteps;
use super::log_targets;
use super::tools::QUICK;
use super::tools::SYNC;
use super::work_mount;
use super::work_mount::Mounting;
use super::write_access;
use crate::devices::Devices;
use crate::devices::ExclusiveOpen;
use crate::runner::ToolCall;
use crate::scan;
use crate::scan::DeviceNumber;
use crate::steps::StepError;
use crate::steps::tool;

const LOG_DIR_PREFIX: &str = "log-target";
const STICK_OPTIONS: &str = "nosuid,nodev,noexec,nosymfollow";
const LOG_MODE: u32 = 0o644;

impl LiveSteps {
    pub(super) async fn log_targets_now(
        &self,
        in_use: &[DiskId],
    ) -> Result<Vec<LogTarget>, StepError> {
        Ok(self.log_targets_on(&self.disks_now().await?, in_use))
    }

    fn log_targets_on(&self, machine: &Machine, in_use: &[DiskId]) -> Vec<LogTarget> {
        log_targets(machine, in_use, |device| is_unmounted(&self.ctx, device))
    }

    async fn disks_now(&self) -> Result<Machine, StepError> {
        let scanned = scan::scan(&self.ctx.runner, &self.ctx.devices, &self.ctx.system)
            .await
            .map_err(|error| refused(&format!("looking at the disks: {error}")))?;
        Ok(scanned.machine())
    }

    pub(super) async fn copy_log_to(&self, to: &str, in_use: &[DiskId]) -> Result<(), StepError> {
        let machine = self.disks_now().await?;
        let target = self
            .log_targets_on(&machine, in_use)
            .into_iter()
            .find(|target| target.device == to)
            .ok_or_else(|| refused(&format!("{to} is not a stick the log can go on")))?;
        let disk = log_targets::disk_of(&machine, to)
            .ok_or_else(|| refused(&format!("{to} is on no disk")))?;
        let untouched = DiskEffect::Untouched;
        let devices = [disk.path.as_str(), target.device.as_str()];
        let flipped = write_access::made_writable(&self.ctx, &devices, &untouched).await?;
        let copied = self.copy_log_onto(&target).await;
        let restored = write_access::back_to_read_only(&self.ctx, &flipped, &untouched).await;
        copied?;
        restored
    }

    async fn copy_log_onto(&self, target: &LogTarget) -> Result<(), StepError> {
        let untouched = DiskEffect::Untouched;
        let stick = Mounting {
            device: &target.device,
            fs: log_targets::mount_type(target.fs),
            options: STICK_OPTIONS,
        };
        let folder = format!("{LOG_DIR_PREFIX}-{}", unique_suffix());
        let mount_point = work_mount::mount_in_work(&self.ctx, &folder, stick, &untouched).await?;
        let copied = copy_log(self.log.path(), &mount_point).await;
        let at = mount_point.display().to_string();
        let sync = ToolCall::write(SYNC, &["--file-system", &at], QUICK);
        let synced = tool::succeeded(&self.ctx.runner, &sync, &untouched).await;
        let unmounted = work_mount::unmount_if_mounted(&self.ctx, &mount_point, &untouched).await;
        if unmounted.is_ok()
            && let Err(error) = tokio::fs::remove_dir(&mount_point).await
        {
            self.log
                .line(&format!("removing {}: {error}", mount_point.display()));
        }
        copied?;
        synced?;
        unmounted
    }
}

fn unique_suffix() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos())
}

fn is_unmounted(ctx: &LiveContext, device: &str) -> bool {
    let Ok(status) = fs::metadata(device) else {
        return false;
    };
    let number = DeviceNumber::of(status.rdev());
    ctx.devices.try_exclusive_open(device, number) == ExclusiveOpen::Free
}

async fn copy_log(log: &Path, folder: &Path) -> Result<(), StepError> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let to = folder.join(format!("mars-install-{seconds}.log"));
    let failed = |error: io::Error| refused(&format!("writing {}: {error}", to.display()));
    let text = tokio::fs::read(log)
        .await
        .map_err(|error| refused(&format!("reading {}: {error}", log.display())))?;
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(LOG_MODE)
        .custom_flags(OFlags::NOFOLLOW.bits().cast_signed())
        .open(&to)
        .await
        .map_err(failed)?;
    file.write_all(&text).await.map_err(failed)?;
    file.sync_all().await.map_err(failed)
}

fn refused(why: &str) -> StepError {
    StepError::new(ErrorCode::ToolFailed, DiskEffect::Untouched)
        .because(FailureReason::LogNotSaved)
        .with_line(why)
}
