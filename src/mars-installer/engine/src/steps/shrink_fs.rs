use std::fs;
use std::time::Duration;

use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::FailureReason;
use mars_install_proto::PlannedShrink;
use mars_install_proto::Refusal;
use mars_install_proto::ShrinkFs;

use super::StepContext;
use super::StepError;
use super::shrink_guard::checked_only_effect;
use super::shrink_guard::cut_short;
use super::shrink_guard::repaired_effect;
use super::tool;
use super::write_image::noting_cleanup;
use crate::devices::Devices;
use crate::runner::BTRFS;
use crate::runner::E2FSCK;
use crate::runner::MOUNT;
use crate::runner::NTFSRESIZE;
use crate::runner::RESIZE2FS;
use crate::runner::Runner;
use crate::runner::SYNC;
use crate::runner::ToolCall;
use crate::runner::UMOUNT;
use crate::scan::linux_fs::read_btrfs_super;
use crate::scan::linux_fs::read_ext_super;
use crate::scan::linux_fs::resize2fs_floor;
use crate::scan::ntfs::DirtyFlag;
use crate::scan::ntfs::ntfsresize_info_call;
use crate::scan::ntfs::parse_resize_info;

const SHORT: Duration = Duration::from_mins(2);
const LONG: Duration = Duration::from_hours(4);
const MOUNT_DIR: &str = "neighbour-mount";
const BTRFS_OPTIONS: &str = "rw,subvolid=5,noatime,skip_balance,nodiscard";
const KIB: u64 = 1024;
const NTFS_SLACK: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FsNow {
    pub(crate) bytes: u64,
    pub(crate) block_bytes: Option<u64>,
    pub(crate) btrfs: Option<BtrfsIdentity>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BtrfsIdentity {
    fsid: String,
    devid: u64,
    incompat_flags: u64,
    compat_ro_flags: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum E2fsckExit {
    Clean,
    Repaired,
    Failed,
}

impl E2fsckExit {
    fn of(exit_code: i32) -> Self {
        match exit_code {
            0 => Self::Clean,
            1 | 2 => Self::Repaired,
            _ => Self::Failed,
        }
    }
}

pub(crate) fn at_target(shrink: &PlannedShrink, bytes: u64) -> bool {
    match shrink.fs {
        ShrinkFs::Ntfs => bytes <= shrink.new_fs_bytes && shrink.new_fs_bytes - bytes < NTFS_SLACK,
        ShrinkFs::Ext4 | ShrinkFs::Btrfs => bytes == shrink.new_fs_bytes,
    }
}

fn refused(refusal: &Refusal, effect: &DiskEffect) -> StepError {
    StepError::new(ErrorCode::DiskChanged, effect.clone()).with_line(format!("{refusal:?}"))
}

pub(crate) async fn read_now<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    shrink: &PlannedShrink,
    dirty: DirtyFlag,
    effect: &DiskEffect,
) -> Result<FsNow, StepError> {
    let device = shrink.path.as_str();
    match shrink.fs {
        ShrinkFs::Ntfs => {
            let info_call = ntfsresize_info_call(device, dirty);
            let output = tool::succeeded(&ctx.runner, &info_call, effect).await?;
            let info =
                parse_resize_info(&String::from_utf8_lossy(&output.stdout)).ok_or_else(|| {
                    StepError::new(ErrorCode::ToolFailed, effect.clone())
                        .because(FailureReason::FilesystemSize)
                        .with_line(format!(
                            "ntfsresize --info said nothing usable about {device}"
                        ))
                })?;
            Ok(FsNow {
                bytes: info.volume_bytes,
                block_bytes: None,
                btrfs: None,
            })
        }
        ShrinkFs::Ext4 => {
            let sup = read_ext_super(&ctx.runner, device)
                .await
                .map_err(|refusal| refused(&refusal, effect))?;
            Ok(FsNow {
                bytes: sup.fs_bytes(),
                block_bytes: Some(sup.block_bytes),
                btrfs: None,
            })
        }
        ShrinkFs::Btrfs => {
            let sup = read_btrfs_super(&ctx.runner, device)
                .await
                .map_err(|refusal| refused(&refusal, effect))?;
            Ok(FsNow {
                bytes: sup.device_bytes,
                block_bytes: None,
                btrfs: Some(BtrfsIdentity {
                    fsid: sup.fsid,
                    devid: sup.devid,
                    incompat_flags: sup.incompat_flags,
                    compat_ro_flags: sup.compat_ro_flags,
                }),
            })
        }
    }
}

pub(crate) async fn prepare<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    shrink: &PlannedShrink,
    now: &FsNow,
) -> Result<(), StepError> {
    let device = shrink.path.as_str();
    match shrink.fs {
        ShrinkFs::Ntfs => {
            let size = shrink.new_fs_bytes.to_string();
            let dry_run =
                ToolCall::new(NTFSRESIZE, &["--no-action", "--size", &size, device], LONG);
            tool::succeeded(&ctx.runner, &dry_run, &DiskEffect::Untouched).await?;
            Ok(())
        }
        ShrinkFs::Ext4 => prepare_ext(ctx, shrink, now).await,
        ShrinkFs::Btrfs => Ok(()),
    }
}

async fn prepare_ext<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    shrink: &PlannedShrink,
    now: &FsNow,
) -> Result<(), StepError> {
    let device = shrink.path.as_str();
    let block_bytes = now
        .block_bytes
        .filter(|block| *block > 0 && shrink.new_fs_bytes.is_multiple_of(*block))
        .ok_or_else(|| {
            StepError::new(ErrorCode::DiskChanged, DiskEffect::Untouched)
                .because(FailureReason::FilesystemSize)
        })?;
    let stamp = ToolCall::rewrite_in_place(E2FSCK, &["-f", "-p", device]);
    let checked = tool::finished(&ctx.runner, &stamp, &checked_only_effect()).await?;
    match E2fsckExit::of(checked.exit_code) {
        E2fsckExit::Clean => {}
        E2fsckExit::Repaired => {
            let repaired = repaired_effect(shrink);
            return Err(StepError::tool_failed(&stamp, &checked, repaired)
                .with_code(ErrorCode::VerifyFailed));
        }
        E2fsckExit::Failed => {
            return Err(StepError::tool_failed(
                &stamp,
                &checked,
                checked_only_effect(),
            ));
        }
    }
    let floor = resize2fs_floor(&ctx.runner, device, block_bytes).await;
    match floor {
        Some(floor) if floor <= shrink.new_fs_bytes => Ok(()),
        _ => Err(
            StepError::new(ErrorCode::DiskChanged, checked_only_effect())
                .because(FailureReason::FilesystemSize),
        ),
    }
}

pub(crate) async fn run<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    shrink: &PlannedShrink,
    before: &FsNow,
) -> Result<(), StepError> {
    let device = shrink.path.as_str();
    let cut = cut_short();
    match shrink.fs {
        ShrinkFs::Ntfs => {
            let size = shrink.new_fs_bytes.to_string();
            let resize = ToolCall::rewrite_in_place(NTFSRESIZE, &["--size", &size, device])
                .with_input("y\n".to_owned());
            tool::succeeded(&ctx.runner, &resize, &cut).await?;
            Ok(())
        }
        ShrinkFs::Ext4 => {
            let size = format!("{}K", shrink.new_fs_bytes / KIB);
            let resize = ToolCall::rewrite_in_place(RESIZE2FS, &[device, &size]);
            tool::succeeded(&ctx.runner, &resize, &cut).await?;
            Ok(())
        }
        ShrinkFs::Btrfs => run_btrfs(ctx, shrink, before).await,
    }
}

async fn run_btrfs<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    shrink: &PlannedShrink,
    before: &FsNow,
) -> Result<(), StepError> {
    let device = shrink.path.as_str();
    let dir = ctx.work_dir.join(MOUNT_DIR);
    fs::create_dir_all(&dir).map_err(|error| {
        StepError::new(ErrorCode::ToolFailed, DiskEffect::Untouched)
            .because(FailureReason::FolderNotMade)
            .with_line(format!("{}: {error}", dir.display()))
    })?;
    let at = dir.to_string_lossy().into_owned();
    let mount = ToolCall::write(
        MOUNT,
        &["-t", "btrfs", "-o", BTRFS_OPTIONS, device, &at],
        SHORT,
    );
    let devid = before
        .btrfs
        .as_ref()
        .expect("a btrfs filesystem is always read with its identity")
        .devid;
    tool::succeeded(&ctx.runner, &mount, &DiskEffect::Untouched).await?;
    let target = format!("{devid}:{}", shrink.new_fs_bytes);
    let resize = ToolCall::rewrite_in_place(BTRFS, &["filesystem", "resize", &target, &at]);
    let resized = tool::succeeded(&ctx.runner, &resize, &checked_only_effect())
        .await
        .map(drop);
    let flush = ToolCall::write(SYNC, &["-f", &at], SHORT);
    let flushed = tool::succeeded(&ctx.runner, &flush, &cut_short())
        .await
        .map(drop);
    let unmount = ToolCall::write(UMOUNT, &[&at], SHORT);
    let unmounted = tool::succeeded(&ctx.runner, &unmount, &cut_short())
        .await
        .map(drop);
    match (resized, flushed) {
        (Err(error), flushed) => {
            return Err(noting_cleanup(noting_cleanup(error, flushed), unmounted));
        }
        (Ok(()), Err(error)) => return Err(noting_cleanup(error, unmounted)),
        (Ok(()), Ok(())) => unmounted?,
    }
    let after = read_now(ctx, shrink, DirtyFlag::Refused, &cut_short()).await?;
    if after.btrfs != before.btrfs {
        return Err(StepError::new(ErrorCode::VerifyFailed, cut_short())
            .because(FailureReason::FilesystemFeaturesChanged));
    }
    Ok(())
}

pub(crate) async fn still_reads<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    shrink: &PlannedShrink,
    before: &FsNow,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let device = shrink.path.as_str();
    match shrink.fs {
        ShrinkFs::Ntfs => {}
        ShrinkFs::Ext4 => {
            let check = ToolCall::new(E2FSCK, &["-f", "-n", device], LONG);
            tool::succeeded(&ctx.runner, &check, effect).await?;
        }
        ShrinkFs::Btrfs => {
            let check = ToolCall::new(BTRFS, &["check", "--readonly", device], LONG);
            tool::succeeded(&ctx.runner, &check, effect).await?;
        }
    }
    let now = read_now(ctx, shrink, DirtyFlag::SetByOurResize, effect).await?;
    if at_target(shrink, now.bytes) && now.btrfs == before.btrfs {
        Ok(())
    } else {
        Err(StepError::new(ErrorCode::VerifyFailed, effect.clone())
            .because(FailureReason::FilesystemSize))
    }
}
