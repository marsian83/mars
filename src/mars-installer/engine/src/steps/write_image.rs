use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use mars_image_writer::VerifyError;
use mars_image_writer::WriteError;
use mars_install_proto::DiskEffect;
use mars_install_proto::ErrorCode;
use mars_install_proto::ErrorDetail;
use mars_install_proto::FailureReason;
use mars_install_proto::Progress;
use tokio::sync::Mutex;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedSender;

use super::Scope;
use super::StepContext;
use super::StepError;
use super::failure::erased_and_unfinished;
use super::target_mounts;
use super::tool;
use crate::devices::Devices;
use crate::runner::BTRFS;
use crate::runner::BTRFSTUNE;
use crate::runner::Effect;
use crate::runner::Runner;
use crate::runner::ToolCall;
use crate::runner::UMOUNT;
use crate::scan;
use crate::state::ProgressSink;

const QUICK: Duration = Duration::from_mins(1);
const TUNE_TIMEOUT: Duration = Duration::from_mins(30);
const RESIZE_TIMEOUT: Duration = Duration::from_mins(5);
const SCRUB_TIMEOUT: Duration = Duration::from_hours(3);
const TOP_LEVEL_ID: &str = "5";
const TOP_LEVEL_DIR: &str = "top-level";
const TOP_LEVEL_IS_DEFAULT: &str = "ID 5 (FS_TREE)";
const FSID_FIELD: &str = "fsid";
const ERROR_SUMMARY: &str = "Error summary:";
pub const SCRUB_FOUND_NOTHING: &str = "no errors found";
const PASSES: u64 = 3;
const WRITE_PASSES_BEFORE: u64 = 0;
const READ_BACK_PASSES_BEFORE: u64 = 1;

#[derive(Debug, Default)]
pub struct CopyControl {
    cancel: Arc<AtomicBool>,
    running: Arc<Mutex<()>>,
}

pub struct WriteInputs<'install> {
    pub image: &'install Path,
    pub device: &'install str,
    pub copy: &'install CopyControl,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageWritten {
    pub image_fsid: String,
    pub fsid: String,
    pub scrub_summary: String,
}

#[derive(Debug, thiserror::Error)]
enum CopyFailed {
    #[error("opening {} for the copy: {source}", device.display())]
    Open { device: PathBuf, source: io::Error },
    #[error(transparent)]
    Write(#[from] WriteError),
    #[error(transparent)]
    ReadBack(#[from] VerifyError),
}

struct CancelWhenDropped(Arc<AtomicBool>);

impl Drop for CancelWhenDropped {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

impl CopyControl {
    pub async fn stop(&self) {
        self.halt().await;
        self.cancel.store(false, Ordering::SeqCst);
    }

    pub async fn halt(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        drop(self.running.lock().await);
    }
}

impl CopyFailed {
    fn code(&self) -> ErrorCode {
        match self {
            Self::Open { .. }
            | Self::Write(
                WriteError::TargetUnusable(_)
                | WriteError::Resources(_)
                | WriteError::TargetWrite { .. }
                | WriteError::Sync(_),
            )
            | Self::ReadBack(VerifyError::Read { .. }) => ErrorCode::ToolFailed,
            Self::Write(
                WriteError::Image(_)
                | WriteError::MediumRead { .. }
                | WriteError::BlockDamaged { .. }
                | WriteError::BlockUndecodable { .. },
            ) => ErrorCode::ImageDamaged,
            Self::Write(WriteError::TargetTooSmall { .. }) => ErrorCode::NotEnoughSpace,
            Self::ReadBack(VerifyError::Differs { .. }) => ErrorCode::VerifyFailed,
            Self::Write(WriteError::Cancelled) | Self::ReadBack(VerifyError::Cancelled) => {
                ErrorCode::Cancelled
            }
        }
    }
}

pub async fn write_image<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    inputs: &WriteInputs<'_>,
    progress: ProgressSink<'_>,
) -> Result<ImageWritten, StepError> {
    let effect = erased_and_unfinished();
    let image_bytes = copy_and_read_back(inputs, progress).await?;
    let image_fsid = read_fsid(&ctx.runner, inputs.device, &effect).await?;
    unseed_with_a_new_id(&ctx.runner, inputs.device, &effect).await?;
    let fsid = read_fsid(&ctx.runner, inputs.device, &effect).await?;
    if fsid == image_fsid {
        return Err(verify_failed("btrfstune left the image's filesystem id")
            .because(FailureReason::ReadBackDiffers));
    }
    scan::unmount_if_mounted(
        &ctx.runner,
        &ctx.system,
        &ctx.work_dir.join(TOP_LEVEL_DIR),
        Effect::Writes,
    )
    .await
    .map_err(|failed| {
        StepError::new(ErrorCode::ToolFailed, effect.clone()).with_line(failed.to_string())
    })?;
    let top_level = target_mounts::mount_top_level(ctx, inputs.device, &effect).await?;
    let settled = settle_filesystem(ctx, &top_level, &effect).await;
    let mount_point = top_level.display().to_string();
    let unmount = ToolCall::write(UMOUNT, &[&mount_point], QUICK);
    let unmounted = tool::succeeded(&ctx.runner, &unmount, &effect)
        .await
        .map(drop);
    let scrub_summary = match settled {
        Ok(summary) => summary,
        Err(error) => return Err(noting_cleanup(error, unmounted)),
    };
    unmounted?;
    let total = image_bytes.saturating_mul(PASSES);
    progress(Progress { done: total, total });
    Ok(ImageWritten {
        image_fsid,
        fsid,
        scrub_summary,
    })
}

pub(crate) fn noting_cleanup(mut error: StepError, cleanup: Result<(), StepError>) -> StepError {
    let Err(failed) = cleanup else {
        return error;
    };
    let note = match failed.detail {
        Some(ErrorDetail {
            tool: Some(tool),
            stderr_tail,
            ..
        }) => format!("cleaning up failed too: {tool}: {}", stderr_tail.join("; ")),
        _ => format!("cleaning up failed too: {:?}", failed.code),
    };
    error.detail_mut().stderr_tail.push(note);
    error
}

pub async fn read_fsid<R: Runner>(
    runner: &R,
    device: &str,
    effect: &DiskEffect,
) -> Result<String, StepError> {
    let dump = ToolCall::new(BTRFS, &["inspect-internal", "dump-super", device], QUICK);
    let output = tool::succeeded(runner, &dump, effect).await?;
    fsid_in(&String::from_utf8_lossy(&output.stdout)).ok_or_else(|| {
        verify_failed(&format!("the superblock of {device} names no fsid"))
            .because(FailureReason::ImageContents)
    })
}

#[must_use]
pub fn fsid_in(dump_super: &str) -> Option<String> {
    dump_super.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some(FSID_FIELD))
            .then(|| words.next())
            .flatten()
            .and_then(|value| uuid::Uuid::parse_str(value).ok())
            .map(|fsid| fsid.to_string())
    })
}

#[must_use]
pub fn scrub_summary_in(scrub_report: &str) -> Option<&str> {
    scrub_report
        .lines()
        .find_map(|line| line.trim().strip_prefix(ERROR_SUMMARY))
        .map(str::trim)
}

async fn copy_and_read_back(
    inputs: &WriteInputs<'_>,
    progress: ProgressSink<'_>,
) -> Result<u64, StepError> {
    let running = Arc::clone(&inputs.copy.running).lock_owned().await;
    let _cancel_when_dropped = CancelWhenDropped(Arc::clone(&inputs.copy.cancel));
    let cancel = Arc::clone(&inputs.copy.cancel);
    let image = inputs.image.to_owned();
    let device = PathBuf::from(inputs.device);
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let copying = tokio::task::spawn_blocking(move || {
        let copied = copy_blocks(&image, &device, &cancel, &sender);
        drop(running);
        copied
    });
    while let Some(sent) = receiver.recv().await {
        progress(sent);
    }
    let copied = copying.await.map_err(|_| {
        StepError::new(ErrorCode::Cancelled, erased_and_unfinished())
            .because(FailureReason::CopyStoppedEarly)
    })?;
    copied.map_err(|failed| {
        StepError::new(failed.code(), erased_and_unfinished()).with_line(failed.to_string())
    })
}

fn copy_blocks(
    image: &Path,
    device: &Path,
    cancel: &AtomicBool,
    sender: &UnboundedSender<Progress>,
) -> Result<u64, CopyFailed> {
    let opening = |source| CopyFailed::Open {
        device: device.to_owned(),
        source,
    };
    let target = mars_image_writer::open_target_for_writing(device).map_err(opening)?;
    let written = mars_image_writer::write(image, target, cancel, &mut |done| {
        send_if_listening(sender, done, WRITE_PASSES_BEFORE);
    })?;
    let target = mars_image_writer::open_target_for_reading(device).map_err(opening)?;
    mars_image_writer::verify(target, &written, cancel, &mut |done| {
        send_if_listening(sender, done, READ_BACK_PASSES_BEFORE);
    })?;
    Ok(written.filesystem_bytes())
}

fn send_if_listening(
    sender: &UnboundedSender<Progress>,
    pass: mars_image_writer::Progress,
    passes_before: u64,
) {
    let earlier = pass.total_bytes.saturating_mul(passes_before);
    let progress = Progress {
        done: earlier.saturating_add(pass.done_bytes),
        total: pass.total_bytes.saturating_mul(PASSES),
    };
    sender.send(progress).ok();
}

async fn settle_filesystem<R: Runner, D: Devices>(
    ctx: &StepContext<R, D>,
    top_level: &Path,
    effect: &DiskEffect,
) -> Result<String, StepError> {
    let runner = &ctx.runner;
    let path = top_level.display().to_string();
    let grow = ToolCall::write(
        BTRFS,
        &["filesystem", "resize", "max", &path],
        RESIZE_TIMEOUT,
    );
    tool::succeeded(runner, &grow, effect).await?;
    target_mounts::check_subvolume_set(ctx, top_level, Scope::Fresh, effect).await?;
    let set_default = ToolCall::write(
        BTRFS,
        &["subvolume", "set-default", TOP_LEVEL_ID, &path],
        QUICK,
    );
    tool::succeeded(runner, &set_default, effect).await?;
    let get_default = ToolCall::new(BTRFS, &["subvolume", "get-default", &path], QUICK);
    let default = tool::succeeded(runner, &get_default, effect).await?;
    if String::from_utf8_lossy(&default.stdout).trim() != TOP_LEVEL_IS_DEFAULT {
        return Err(verify_failed("the default subvolume is not the top level")
            .because(FailureReason::ImageContents));
    }
    let scrub = ToolCall::write(BTRFS, &["scrub", "start", "-B", &path], SCRUB_TIMEOUT);
    let scrubbed = tool::succeeded(runner, &scrub, effect).await?;
    let report = String::from_utf8_lossy(&scrubbed.stdout);
    let summary = scrub_summary_in(&report).ok_or_else(|| {
        verify_failed("the scrub printed no error summary").because(FailureReason::ImageContents)
    })?;
    if summary != SCRUB_FOUND_NOTHING {
        return Err(verify_failed(&format!("the scrub found errors: {summary}"))
            .because(FailureReason::ImageContents));
    }
    let stats = ToolCall::new(BTRFS, &["device", "stats", "--check", &path], QUICK);
    tool::succeeded(runner, &stats, effect).await?;
    Ok(summary.to_owned())
}

async fn unseed_with_a_new_id<R: Runner>(
    runner: &R,
    device: &str,
    effect: &DiskEffect,
) -> Result<(), StepError> {
    let unseed = ToolCall::write(BTRFSTUNE, &["-f", "-S0", device], TUNE_TIMEOUT);
    tool::succeeded(runner, &unseed, effect).await?;
    let new_id = ToolCall::write(BTRFSTUNE, &["-f", "-u", device], TUNE_TIMEOUT);
    tool::succeeded(runner, &new_id, effect).await?;
    Ok(())
}

fn verify_failed(what: &str) -> StepError {
    StepError::new(ErrorCode::VerifyFailed, erased_and_unfinished()).with_line(what)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fsid_is_the_superblock_line_not_the_device_item() {
        let dump = "superblock: bytenr=65536, device=/dev/mapper/root\n\
            csum_type\t\t0 (crc32c)\n\
            fsid\t\t\t5B2C1A52-3B9E-4C55-9A0E-2F63A3B1C0DE\n\
            metadata_uuid\t\t00000000-0000-0000-0000-000000000000\n\
            dev_item.fsid\t\t5b2c1a52-3b9e-4c55-9a0e-2f63a3b1c0de [match]\n";
        assert_eq!(
            fsid_in(dump).as_deref(),
            Some("5b2c1a52-3b9e-4c55-9a0e-2f63a3b1c0de")
        );
        assert_eq!(
            fsid_in("dev_item.fsid\t\t5b2c1a52-3b9e-4c55-9a0e-2f63a3b1c0de\n"),
            None
        );
        assert_eq!(fsid_in("fsid\t\tnot-a-uuid\n"), None);
    }

    #[test]
    fn the_written_root_stops_being_a_seed_before_it_gets_its_own_id() {
        let mut runner = crate::runner::FakeRunner::default();
        let unseed = "/usr/bin/btrfstune -f -S0 /dev/mapper/root";
        let new_id = "/usr/bin/btrfstune -f -u /dev/mapper/root";
        runner.reply(unseed, 0, "");
        runner.reply(new_id, 0, "");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime
            .block_on(unseed_with_a_new_id(
                &runner,
                "/dev/mapper/root",
                &erased_and_unfinished(),
            ))
            .unwrap();
        assert_eq!(runner.command_lines(), [unseed, new_id]);
    }

    #[test]
    fn the_scrub_summary_is_read_from_its_report() {
        let clean = "Starting scrub on devid 1\nScrub started:    Thu Dec 10 16:00:00 2026\n\
            Status:           finished\nDuration:         0:00:41\n\
            Error summary:    no errors found\n";
        assert_eq!(scrub_summary_in(clean), Some(SCRUB_FOUND_NOTHING));
        let damaged = "Error summary:    csum=3\n  Corrected:      0\n";
        assert_eq!(scrub_summary_in(damaged), Some("csum=3"));
        assert_eq!(scrub_summary_in("Status: aborted\n"), None);
    }

    #[test]
    fn progress_runs_through_write_then_read_back_then_scrub() {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let pass = mars_image_writer::Progress {
            done_bytes: 25,
            total_bytes: 100,
        };
        send_if_listening(&sender, pass, WRITE_PASSES_BEFORE);
        send_if_listening(&sender, pass, READ_BACK_PASSES_BEFORE);
        assert_eq!(
            receiver.try_recv().unwrap(),
            Progress {
                done: 25,
                total: 300
            }
        );
        assert_eq!(
            receiver.try_recv().unwrap(),
            Progress {
                done: 125,
                total: 300
            }
        );
    }
}
