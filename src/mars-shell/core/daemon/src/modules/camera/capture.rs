use std::ffi::OsString;
use std::io;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use thiserror::Error;
use tokio::fs;
use tokio::process::{Child, Command};
use tokio::time;

pub(super) const PROGRAM: &str = "gst-launch-1.0";
pub(super) const FINISH_LIMIT: Duration = Duration::from_secs(10);
const STILL_LIMIT: Duration = Duration::from_secs(5);
const JPEG_QUALITY: u32 = 92;
const CLIP_WIDTH: u32 = 1280;
const CLIP_HEIGHT: u32 = 720;
const CLIP_VIDEO_KILOBITS_PER_SECOND: u32 = 2500;
const CLIP_FRAMES_BETWEEN_KEYFRAMES: u32 = 60;
const CLIP_AUDIO_BITS_PER_SECOND: u32 = 96_000;
const ELEMENT_ERROR: &str = "ERROR: from element ";

#[derive(Debug, Error)]
pub(super) enum CaptureError {
    #[error("{PROGRAM}: {0}")]
    Program(io::Error),
    #[error("{0}")]
    Failed(String),
    #[error("the camera gave no picture in {} s", STILL_LIMIT.as_secs())]
    NoPicture,
    #[error("the clip didn't finish in {} s", FINISH_LIMIT.as_secs())]
    Unfinished,
    #[error("{}: {source}", path.display())]
    File { path: PathBuf, source: io::Error },
}

#[derive(Debug, Default)]
pub(super) struct Complaint {
    first_element_error: Option<String>,
    last_line: Option<String>,
}

impl Complaint {
    pub(super) fn heard(&mut self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }
        if self.first_element_error.is_none() {
            self.first_element_error = line
                .strip_prefix(ELEMENT_ERROR)
                .and_then(|after| after.split_once(": "))
                .map(|(_, message)| message.to_string());
        }
        self.last_line = Some(line.to_string());
    }

    #[must_use]
    pub(super) fn words(self, status: ExitStatus) -> String {
        self.first_element_error
            .or(self.last_line)
            .unwrap_or_else(|| format!("{PROGRAM} ended: {status}"))
    }
}

fn words(words: &[&str]) -> Vec<OsString> {
    words.iter().map(OsString::from).collect()
}

fn assigned(property: &str, path: &Path) -> OsString {
    let mut assignment = OsString::from(format!("{property}="));
    assignment.push(path);
    assignment
}

#[must_use]
pub(super) fn still_arguments(device: &Path, photo: &Path) -> Vec<OsString> {
    let mut arguments = words(&["-q", "v4l2src"]);
    arguments.push(assigned("device", device));
    arguments.extend(words(&[
        "num-buffers=1",
        "!",
        "videoconvert",
        "!",
        "jpegenc",
    ]));
    arguments.push(format!("quality={JPEG_QUALITY}").into());
    arguments.extend(words(&["!", "filesink"]));
    arguments.push(assigned("location", photo));
    arguments
}

#[must_use]
pub(super) fn clip_arguments(device: &Path, video: &Path) -> Vec<OsString> {
    let mut arguments = words(&["-q", "-e", "v4l2src"]);
    arguments.push(assigned("device", device));
    arguments.extend(words(&["!", "videoconvert", "!", "vapostproc", "!"]));
    arguments.push(
        format!("video/x-raw(memory:VAMemory),width={CLIP_WIDTH},height={CLIP_HEIGHT}").into(),
    );
    arguments.extend(words(&["!", "vah264enc"]));
    arguments.push(format!("bitrate={CLIP_VIDEO_KILOBITS_PER_SECOND}").into());
    arguments.push(format!("key-int-max={CLIP_FRAMES_BETWEEN_KEYFRAMES}").into());
    arguments.extend(words(&[
        "!",
        "h264parse",
        "!",
        "mux.",
        "pulsesrc",
        "!",
        "audioconvert",
        "!",
        "audioresample",
        "!",
        "fdkaacenc",
    ]));
    arguments.push(format!("bitrate={CLIP_AUDIO_BITS_PER_SECOND}").into());
    arguments.extend(words(&[
        "!",
        "mux.",
        "mp4mux",
        "name=mux",
        "faststart=true",
        "!",
        "filesink",
    ]));
    arguments.push(assigned("location", video));
    arguments
}

#[must_use]
pub(super) fn capture_command(arguments: Vec<OsString>) -> Command {
    let mut command = std::process::Command::new(PROGRAM);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    mars_fetch::stop_with_core(&mut command);
    let mut command = Command::from(command);
    command.kill_on_drop(true);
    command
}

pub(super) async fn remove_if_present(path: &Path) {
    match fs::remove_file(path).await {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => log::warn!("camera: removing {}: {error}", path.display()),
    }
}

pub(super) fn still_started(device: &Path, photo: &Path) -> Result<Child, CaptureError> {
    capture_command(still_arguments(device, photo))
        .spawn()
        .map_err(CaptureError::Program)
}

pub(super) async fn still_finished(still: Child, photo: &Path) -> Result<(), CaptureError> {
    let Ok(ran) = time::timeout(STILL_LIMIT, still.wait_with_output()).await else {
        remove_if_present(photo).await;
        return Err(CaptureError::NoPicture);
    };
    let output = ran.map_err(CaptureError::Program)?;
    if output.status.success() {
        return Ok(());
    }
    remove_if_present(photo).await;
    let mut complaint = Complaint::default();
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        complaint.heard(line);
    }
    Err(CaptureError::Failed(complaint.words(output.status)))
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;

    use super::*;

    #[test]
    fn the_first_element_error_says_why_else_the_last_line() {
        let mut busy = Complaint::default();
        for line in [
            "ERROR: from element /GstPipeline:pipeline0/GstV4l2Src:v4l2src0: Device '/dev/video0' is busy",
            "Additional debug info:",
            "ERROR: from element /GstPipeline:pipeline0/GstFileSink:filesink0: Failed to start",
            "Failed to set pipeline to PAUSED.",
        ] {
            busy.heard(line);
        }
        let failed = ExitStatus::from_raw(255 << 8);
        assert_eq!(busy.words(failed), "Device '/dev/video0' is busy");

        let mut plain = Complaint::default();
        plain.heard("WARNING: erroneous pipeline: no element \"vah264enc\"");
        plain.heard("");
        assert_eq!(
            plain.words(failed),
            "WARNING: erroneous pipeline: no element \"vah264enc\""
        );
        assert_eq!(
            Complaint::default().words(failed),
            "gst-launch-1.0 ended: exit status: 255"
        );
    }
}
