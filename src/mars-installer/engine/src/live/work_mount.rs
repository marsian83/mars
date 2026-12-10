use std::path::Path;
use std::path::PathBuf;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;

use super::live_steps::LiveContext;
use super::tools::MOUNT;
use super::tools::QUICK;
use super::tools::UMOUNT;
use crate::runner::ToolCall;
use crate::steps::StepError;
use crate::steps::tool;

const MOUNTINFO: &str = "self/mountinfo";
const MOUNT_POINT_FIELD: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Mounting<'mount> {
    pub(super) device: &'mount str,
    pub(super) fs: &'mount str,
    pub(super) options: &'mount str,
}

pub(super) async fn mount_in_work(
    ctx: &LiveContext,
    folder: &str,
    mounting: Mounting<'_>,
    effect: &DiskEffect,
) -> Result<PathBuf, StepError> {
    let mount_point = ctx.work_dir.join(folder);
    tokio::fs::create_dir_all(&mount_point)
        .await
        .map_err(|error| {
            StepError::new(ErrorCode::ToolFailed, effect.clone())
                .because(FailureReason::FolderNotMade)
                .with_line(format!("{}: {error}", mount_point.display()))
        })?;
    let at = mount_point.display().to_string();
    let mount = ToolCall::write(
        MOUNT,
        &[
            "--types",
            mounting.fs,
            "--options",
            mounting.options,
            mounting.device,
            &at,
        ],
        QUICK,
    );
    tool::succeeded(&ctx.runner, &mount, effect).await?;
    Ok(mount_point)
}

pub(super) async fn unmount_if_mounted(
    ctx: &LiveContext,
    at: &Path,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    if !is_mounted(ctx, at, effect).await? {
        return Ok(());
    }
    let place = at.display().to_string();
    let call = ToolCall::write(UMOUNT, &["--recursive", &place], QUICK);
    tool::succeeded(&ctx.runner, &call, effect).await?;
    if is_mounted(ctx, at, effect).await? {
        return Err(StepError::new(ErrorCode::VerifyFailed, effect.clone())
            .because(FailureReason::ReleaseFailed)
            .with_line(format!("{place} is still mounted")));
    }
    Ok(())
}

async fn is_mounted(ctx: &LiveContext, at: &Path, effect: &DiskEffect) -> Result<bool, StepError> {
    let mountinfo = tokio::fs::read_to_string(ctx.system.proc.join(MOUNTINFO))
        .await
        .map_err(|error| {
            StepError::new(ErrorCode::ToolFailed, effect.clone())
                .because(FailureReason::MountsUnreadable)
                .with_line(error.to_string())
        })?;
    Ok(mounted_at(&mountinfo, at))
}

fn mounted_at(mountinfo: &str, at: &Path) -> bool {
    let place = at.display().to_string();
    mountinfo
        .lines()
        .filter_map(|line| line.split(' ').nth(MOUNT_POINT_FIELD))
        .any(|mount_point| mount_point == place)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNTINFO_TEXT: &str = "\
22 1 0:21 / / rw,relatime shared:1 - overlay airootfs rw
96 22 254:0 / /run/mars-install/engine/work/repair-top ro,relatime - btrfs /dev/mapper/root ro,rescue=nologreplay,subvolid=5
";

    #[test]
    fn a_folder_is_mounted_only_when_it_is_a_mount_point() {
        let work = Path::new("/run/mars-install/engine/work");
        assert!(mounted_at(MOUNTINFO_TEXT, &work.join("repair-top")));
        assert!(!mounted_at(MOUNTINFO_TEXT, &work.join("target")));
        assert!(!mounted_at(MOUNTINFO_TEXT, work));
    }
}
