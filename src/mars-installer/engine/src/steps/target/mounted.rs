use std::path::Path;
use std::time::Duration;

use mars_install_proto::DiskEffect;

use super::failures;
use super::layout;
use super::layout::EspPlace;
use super::layout::InstalledDisk;
use super::target_system::TargetSystem;
use crate::devices::Devices;
use crate::runner::FINDMNT;
use crate::runner::MOUNT;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::runner::UMOUNT;
use crate::steps::StepContext;
use crate::steps::StepError;
use crate::steps::failure::erased_and_unfinished;
use crate::steps::target_mounts::MOUNT_OPTIONS;
use crate::steps::target_mounts::SUBVOLUMES;
use crate::steps::tool;

const MOUNT_TIMEOUT: Duration = Duration::from_secs(30);
const UNMOUNT_TIMEOUT: Duration = Duration::from_mins(2);
const QUERY_TIMEOUT: Duration = Duration::from_secs(30);
const NOTHING_FOUND: i32 = 1;
const TARGET_FOLDER: &str = "target";
const ESP_MOUNT_OPTIONS: &str = "umask=0077";
const WINDOWS_ESP_MOUNT_OPTIONS: &str = "ro,umask=0077";

pub async fn mount_target<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    disk: &InstalledDisk,
) -> Result<TargetSystem, StepError> {
    let effect = erased_and_unfinished();
    let root = context.work_dir.join(TARGET_FOLDER);
    tokio::fs::create_dir_all(&root).await.map_err(|error| {
        failures::host_file_failed(&root.display().to_string(), &error, &effect)
    })?;
    let root = root.display().to_string();
    let runner = &context.runner;
    if !mount_points(runner, &["--mountpoint", &root], &effect)
        .await?
        .is_empty()
    {
        unmount_recursively(runner, &root, &effect).await?;
    }
    let target = TargetSystem::new(root);
    let device = disk.root_device();
    for subvolume in SUBVOLUMES {
        let options = format!("{MOUNT_OPTIONS},subvol={}", subvolume.name);
        let at = target.host_path(&format!("/{}", subvolume.mount_point));
        let at = at.trim_end_matches('/');
        mount(runner, "btrfs", &options, &device, at, &effect).await?;
    }
    mount_esp(context, &target, disk).await?;
    if let EspPlace::Windows { .. } = disk.esp {
        let boot_at = target.host_path(layout::XBOOTLDR_MOUNT_POINT);
        mount(
            runner,
            "vfat",
            ESP_MOUNT_OPTIONS,
            &disk.boot_device(),
            &boot_at,
            &effect,
        )
        .await?;
    }
    Ok(target)
}

pub async fn mount_esp<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    target: &TargetSystem,
    disk: &InstalledDisk,
) -> Result<(), StepError> {
    let effect = erased_and_unfinished();
    let options = match disk.esp {
        EspPlace::Ours => ESP_MOUNT_OPTIONS,
        EspPlace::Windows { .. } => WINDOWS_ESP_MOUNT_OPTIONS,
    };
    let at = target.host_path(layout::ESP_MOUNT_POINT);
    mount(
        &context.runner,
        "vfat",
        options,
        &disk.esp_device(),
        &at,
        &effect,
    )
    .await
}

pub async fn unmount_esp<R: Runner, D: Devices>(
    context: &StepContext<R, D>,
    target: &TargetSystem,
) -> Result<(), StepError> {
    let effect = erased_and_unfinished();
    let at = target.host_path(layout::ESP_MOUNT_POINT);
    let runner = &context.runner;
    if mount_points(runner, &["--mountpoint", &at], &effect)
        .await?
        .is_empty()
    {
        return Ok(());
    }
    unmount_recursively(runner, &at, &effect).await
}

#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a separate input of one call and no subset of them is passed around together"
)]
async fn mount<R: Runner>(
    runner: &R,
    kind: &str,
    options: &str,
    device: &str,
    at: &str,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let call = ToolCall::write(
        MOUNT,
        &["--types", kind, "--options", options, device, at],
        MOUNT_TIMEOUT,
    );
    tool::succeeded(runner, &call, effect).await?;
    Ok(())
}

pub(super) async fn unmount_recursively<R: Runner>(
    runner: &R,
    at: &str,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let call = ToolCall::write(UMOUNT, &["--recursive", at], UNMOUNT_TIMEOUT);
    tool::succeeded(runner, &call, effect).await?;
    Ok(())
}

pub(super) async fn mount_points<R: Runner>(
    runner: &R,
    query: &[&str],
    effect: &DiskEffect,
) -> Result<Vec<String>, StepError> {
    let mut args = vec!["--list", "--noheadings", "--output", "TARGET"];
    args.extend_from_slice(query);
    let call = ToolCall::new(FINDMNT, &args, QUERY_TIMEOUT);
    let output = tool::finished(runner, &call, effect).await?;
    let listed = String::from_utf8_lossy(&output.stdout);
    let points: Vec<String> = listed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    match output.exit_code {
        0 if !points.is_empty() && points.iter().all(|point| Path::new(point).is_absolute()) => {
            Ok(points)
        }
        NOTHING_FOUND if points.is_empty() => Ok(Vec::new()),
        _ => Err(StepError::tool_failed(&call, &output, effect.clone())),
    }
}
