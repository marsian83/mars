use std::time::Duration;

use mars_install_proto::Progress;
use mars_install_proto::Refusal;
use mars_install_proto::ShrinkFs;

use super::BesideState;
use super::beside_gates::ShrinkFacts;
use super::beside_gates::disk_refusal;
use super::beside_gates::shrink_judgement;
use super::beside_state::CheckedShrink;
use super::now::scan_filled;
use crate::devices::Devices;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::scan;
use crate::scan::PartFacts;
use crate::state::ProgressSink;
use crate::state::ShrinkBounds;
use crate::state::ShrinkTarget;
use crate::steps::StepContext;

const E2FSCK: &str = "/usr/bin/e2fsck";
const BTRFS: &str = "/usr/bin/btrfs";
const LONG_CHECK: Duration = Duration::from_secs(3 * 3600);
const READ_TIMEOUT: Duration = Duration::from_secs(120);
const STAGES: u64 = 4;
const E2FSCK_OPERATIONAL_ERROR: i32 = 8;

fn cant_tell(what: &str) -> Refusal {
    Refusal::CantTell {
        what: what.to_owned(),
    }
}

fn stage(progress: ProgressSink<'_>, done: u64) {
    progress(Progress {
        done,
        total: STAGES,
    });
}

pub async fn check_shrink_now<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    state: &BesideState,
    target: &ShrinkTarget,
    progress: ProgressSink<'_>,
) -> Result<ShrinkBounds, Refusal> {
    stage(progress, 0);
    let (scan, survey) = scan_filled(ctx, state)
        .await
        .map_err(|_| cant_tell("the machine"))?;
    let index = scan
        .disks
        .iter()
        .position(|disk| disk.view.id == target.disk && disk.view.sequence == Some(target.sequence))
        .ok_or_else(|| cant_tell(&target.disk.0))?;
    let (disk, surveyed) = (&scan.disks[index], &survey.disks[index]);
    if let Some(why) = disk_refusal(disk, surveyed, &survey) {
        return Err(why);
    }
    let facts = shrink_judgement(disk, surveyed, &survey, state, target.partition)?;
    let part = surveyed
        .part(target.partition)
        .ok_or_else(|| cant_tell(&disk.view.path))?;
    if facts.fs == ShrinkFs::Ntfs {
        stage(progress, STAGES);
        return Ok(bounds_of(&facts));
    }
    let checked = match facts.fs {
        ShrinkFs::Ext4 => check_ext(ctx, part, progress).await?,
        ShrinkFs::Btrfs => check_btrfs(ctx, part, progress).await?,
        ShrinkFs::Ntfs => return Err(cant_tell(&part.path)),
    };
    state.remember(&disk.view.id.0, target.partition, checked);
    let fresh = shrink_judgement(disk, surveyed, &survey, state, target.partition)?;
    stage(progress, STAGES);
    Ok(bounds_of(&fresh))
}

fn bounds_of(facts: &ShrinkFacts) -> ShrinkBounds {
    ShrinkBounds {
        min_keep_bytes: facts.min_keep,
        max_keep_bytes: facts.max_keep,
    }
}

async fn check_ext<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    part: &PartFacts,
    progress: ProgressSink<'_>,
) -> Result<CheckedShrink, Refusal> {
    let before = scan::read_ext_super(&ctx.runner, &part.path).await?;
    stage(progress, 1);
    let call = ToolCall::new(E2FSCK, &["-fn", &part.path], LONG_CHECK);
    let output = ctx
        .runner
        .run(&call)
        .await
        .map_err(|_| cant_tell(&part.path))?;
    match output.exit_code {
        0 => {}
        code if code >= E2FSCK_OPERATIONAL_ERROR => return Err(cant_tell(&part.path)),
        _ => {
            return Err(Refusal::ShrinkCheckFailed {
                device: part.path.clone(),
            });
        }
    }
    stage(progress, 2);
    let after = scan::read_ext_super(&ctx.runner, &part.path).await?;
    if after.sha256 != before.sha256 {
        return Err(Refusal::ShrinkCheckStale);
    }
    let floor = scan::resize2fs_floor(&ctx.runner, &part.path, after.block_bytes)
        .await
        .unwrap_or_else(|| scan::estimated_ext_floor(&after));
    stage(progress, 3);
    Ok(CheckedShrink {
        superblock: after.sha256,
        floor_bytes: floor,
        fs: ShrinkFs::Ext4,
    })
}

async fn check_btrfs<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    part: &PartFacts,
    progress: ProgressSink<'_>,
) -> Result<CheckedShrink, Refusal> {
    let before = scan::read_btrfs_super(&ctx.runner, &part.path).await?;
    stage(progress, 1);
    let call = ToolCall::new(BTRFS, &["check", "--readonly", &part.path], LONG_CHECK);
    let output = ctx
        .runner
        .run(&call)
        .await
        .map_err(|_| cant_tell(&part.path))?;
    if !output.succeeded() {
        return Err(Refusal::ShrinkCheckFailed {
            device: part.path.clone(),
        });
    }
    stage(progress, 2);
    let minimum = min_dev_size(ctx, part)
        .await
        .ok_or_else(|| cant_tell(&part.path))?;
    let allocated = allocated_bytes(ctx, part)
        .await
        .ok_or_else(|| cant_tell(&part.path))?;
    let after = scan::read_btrfs_super(&ctx.runner, &part.path).await?;
    if after.sha256 != before.sha256 {
        return Err(Refusal::ShrinkCheckStale);
    }
    stage(progress, 3);
    Ok(CheckedShrink {
        superblock: after.sha256,
        floor_bytes: minimum.max(allocated),
        fs: ShrinkFs::Btrfs,
    })
}

async fn min_dev_size<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    part: &PartFacts,
) -> Option<u64> {
    let target = scan::mount_read_only(&ctx.runner, &ctx.work_dir, &part.path, "btrfs").await?;
    let at = target.to_string_lossy().into_owned();
    let call = ToolCall::new(
        BTRFS,
        &["inspect-internal", "min-dev-size", &at],
        READ_TIMEOUT,
    );
    let output = ctx.runner.run(&call).await.ok();
    scan::unmount(&ctx.runner, &target).await;
    let output = output.filter(|output| output.succeeded())?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.split_whitespace().next()?.parse().ok()
}

async fn allocated_bytes<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    part: &PartFacts,
) -> Option<u64> {
    let call = ToolCall::new(
        BTRFS,
        &["filesystem", "show", "--raw", &part.path],
        READ_TIMEOUT,
    );
    let output = ctx.runner.run(&call).await.ok()?;
    if !output.succeeded() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next()? == "devid").then_some(())?;
        let used_at = line.split_whitespace().position(|word| word == "used")?;
        line.split_whitespace().nth(used_at + 1)?.parse().ok()
    })
}
