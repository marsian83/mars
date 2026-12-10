use std::fs;
use std::path::Path;
use std::time::Duration;

use super::SystemView;
use crate::runner::Effect;
use crate::runner::Runner;
use crate::runner::ToolCall;

const UMOUNT: &str = "/usr/bin/umount";
const UMOUNT_TIMEOUT: Duration = Duration::from_mins(1);
const MOUNT_POINT_FIELD: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct MountCleanupFailed(String);

pub(crate) async fn unmount<R: Runner>(
    runner: &R,
    target: &Path,
    effect: Effect,
) -> Result<(), MountCleanupFailed> {
    let at = target.to_string_lossy().into_owned();
    let call = ToolCall {
        effect,
        ..ToolCall::new(UMOUNT, &[&at], UMOUNT_TIMEOUT)
    };
    let output = runner
        .run(&call)
        .await
        .map_err(|error| MountCleanupFailed(error.to_string()))?;
    if output.succeeded() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    Err(MountCleanupFailed(format!(
        "{call} ended with {}: {}",
        output.exit_code,
        stderr.trim()
    )))
}

pub(crate) async fn unmount_if_mounted<R: Runner>(
    runner: &R,
    system: &SystemView,
    target: &Path,
    effect: Effect,
) -> Result<(), MountCleanupFailed> {
    let mountinfo = fs::read_to_string(system.proc.join("self/mountinfo"))
        .map_err(|error| MountCleanupFailed(format!("reading the mounts: {error}")))?;
    let at = target.to_string_lossy();
    let mounted = mountinfo
        .lines()
        .any(|line| line.split(' ').nth(MOUNT_POINT_FIELD) == Some(at.as_ref()));
    if mounted {
        unmount(runner, target, effect).await
    } else {
        Ok(())
    }
}
