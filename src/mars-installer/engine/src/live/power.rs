use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use mars_install_proto::DiskEffect;

use super::live_steps::LiveSteps;
use super::unfinished::MOUNT;
use super::unfinished::UMOUNT;
use crate::runner::ToolCall;
use crate::state::PowerAction;
use crate::steps::StepError;
use crate::steps::StepErrorCode;
use crate::steps::done;
use crate::steps::tool;

const SYSTEMCTL: &str = "/usr/bin/systemctl";
const BLKID: &str = "/usr/bin/blkid";
const BLOCKDEV: &str = "/usr/bin/blockdev";
const SYNC: &str = "/usr/bin/sync";
const POWER_TIMEOUT: Duration = Duration::from_secs(30);
const QUICK: Duration = Duration::from_secs(30);
const LOG_DIR: &str = "log-target";
const LOG_FILESYSTEMS: [&str; 3] = ["vfat", "exfat", "ext4"];

impl LiveSteps {
    pub(super) async fn power_now(&self, action: PowerAction) -> Result<(), StepError> {
        let session = self.session.lock().await.take();
        let released = session.and_then(|session| session.released);
        if action == PowerAction::Restart
            && let Some(released) = &released
        {
            self.log.line("restarting into the installed system");
            return done::restart(&self.ctx, released).await;
        }
        let verb = match action {
            PowerAction::Restart => "reboot",
            PowerAction::PowerOff => "poweroff",
        };
        let call = ToolCall::write(SYSTEMCTL, &[verb], POWER_TIMEOUT);
        tool::succeeded(&self.ctx.runner, &call, &DiskEffect::Untouched).await?;
        Ok(())
    }

    pub(super) async fn copy_log_to(&self, to: &str) -> Result<(), StepError> {
        let untouched = DiskEffect::Untouched;
        let disk = self.log_device_disk(to).await?;
        let probe = ToolCall::new(BLKID, &["-p", "-o", "value", "-s", "TYPE", to], QUICK);
        let output = tool::succeeded(&self.ctx.runner, &probe, &untouched).await?;
        let kind = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !LOG_FILESYSTEMS.contains(&kind.as_str()) {
            return Err(refused(&format!(
                "{to} holds {kind}, not FAT, exFAT or ext4"
            )));
        }
        let disk_node = format!("/dev/{disk}");
        let set_rw = ToolCall::write(BLOCKDEV, &["--setrw", &disk_node, to], QUICK);
        tool::succeeded(&self.ctx.runner, &set_rw, &untouched).await?;
        let copied = self.copy_log_onto(to, &kind).await;
        let set_ro = ToolCall::write(BLOCKDEV, &["--setro", to, &disk_node], QUICK);
        let read_only_again = tool::succeeded(&self.ctx.runner, &set_ro, &untouched).await;
        copied?;
        read_only_again.map(|_| ())
    }

    async fn copy_log_onto(&self, to: &str, kind: &str) -> Result<(), StepError> {
        let untouched = DiskEffect::Untouched;
        let mount_point = self.ctx.work_dir.join(LOG_DIR);
        tokio::fs::create_dir_all(&mount_point)
            .await
            .map_err(|error| refused(&format!("making {}: {error}", mount_point.display())))?;
        let at = mount_point.display().to_string();
        let mount = ToolCall::write(
            MOUNT,
            &["--types", kind, "--options", "nosuid,nodev,noexec", to, &at],
            QUICK,
        );
        tool::succeeded(&self.ctx.runner, &mount, &untouched).await?;
        let copied = copy_log(self.log.path(), &mount_point).await;
        let sync = ToolCall::write(SYNC, &["--file-system", &at], QUICK);
        let synced = tool::succeeded(&self.ctx.runner, &sync, &untouched).await;
        let unmount = ToolCall::write(UMOUNT, &[&at], QUICK);
        let unmounted = tool::succeeded(&self.ctx.runner, &unmount, &untouched).await;
        copied?;
        synced?;
        unmounted.map(|_| ())
    }

    async fn log_device_disk(&self, to: &str) -> Result<String, StepError> {
        let name = to
            .strip_prefix("/dev/")
            .filter(|name| !name.is_empty() && !name.contains('/'))
            .ok_or_else(|| refused(&format!("{to} is not a partition")))?;
        let is_block = tokio::fs::metadata(to)
            .await
            .is_ok_and(|status| status.file_type().is_block_device());
        let in_sysfs = self.ctx.system.sys.join("class/block").join(name);
        let disk = tokio::fs::canonicalize(&in_sysfs)
            .await
            .ok()
            .filter(|path| path.join("partition").is_file())
            .and_then(|path| path.parent()?.file_name()?.to_str().map(str::to_owned));
        let (true, Some(disk)) = (is_block, disk) else {
            return Err(refused(&format!("{to} is not a partition")));
        };
        let held = self.session.lock().await;
        let target = held
            .as_ref()
            .map(|session| session.prepared.target.disk().view.path.clone());
        if target.as_deref() == Some(format!("/dev/{disk}").as_str()) {
            return Err(refused(
                "the log never goes on the disk Mars is installed on",
            ));
        }
        Ok(disk)
    }
}

async fn copy_log(log: &Path, folder: &Path) -> Result<(), StepError> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let to = folder.join(format!("mars-install-{seconds}.log"));
    tokio::fs::copy(log, &to)
        .await
        .map(|_| ())
        .map_err(|error| refused(&format!("copying the log to {}: {error}", to.display())))
}

fn refused(why: &str) -> StepError {
    StepError::new(StepErrorCode::ToolFailed, DiskEffect::Untouched)
        .about(format!("saving the log: {why}"))
}
