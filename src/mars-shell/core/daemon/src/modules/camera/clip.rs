use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use rustix::process::{Pid, Signal};
use tokio::fs;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStderr};
use tokio::task::JoinSet;
use tokio::time;

use super::capture::{self, CaptureError, Complaint, FINISH_LIMIT};
use super::capture_folder;

pub(super) struct Clip {
    child: Child,
    device: PathBuf,
    pub others_seen: bool,
    video: PathBuf,
    unfinished: PathBuf,
    complaint: JoinSet<Complaint>,
}

async fn complaint_heard(stderr: ChildStderr) -> Complaint {
    let mut complaint = Complaint::default();
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        complaint.heard(&line);
    }
    complaint
}

impl Clip {
    pub(super) fn start(device: &Path, video: PathBuf) -> Result<Clip, CaptureError> {
        let unfinished = capture_folder::unfinished(&video);
        let mut child = capture::capture_command(capture::clip_arguments(device, &unfinished))
            .spawn()
            .map_err(CaptureError::Program)?;
        let mut complaint = JoinSet::new();
        if let Some(stderr) = child.stderr.take() {
            complaint.spawn(complaint_heard(stderr));
        }
        Ok(Clip {
            child,
            device: device.to_path_buf(),
            others_seen: false,
            video,
            unfinished,
            complaint,
        })
    }

    #[must_use]
    pub(super) fn device(&self) -> &Path {
        &self.device
    }

    #[must_use]
    pub(super) fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    pub(super) async fn exited(&mut self) -> io::Result<ExitStatus> {
        self.child.wait().await
    }

    pub(super) async fn finished(mut self) -> Result<PathBuf, CaptureError> {
        let interrupted = self.interrupted();
        let Ok(waited) = time::timeout(FINISH_LIMIT, self.child.wait()).await else {
            self.discarded().await;
            return Err(CaptureError::Unfinished);
        };
        let status = match waited {
            Ok(status) => status,
            Err(error) => {
                self.discarded().await;
                return Err(CaptureError::Program(error));
            }
        };
        if !(interrupted && status.success()) {
            return Err(CaptureError::Failed(self.ended_itself(status).await));
        }
        if let Err(source) = fs::rename(&self.unfinished, &self.video).await {
            capture::remove_if_present(&self.unfinished).await;
            return Err(CaptureError::File {
                path: self.video,
                source,
            });
        }
        Ok(self.video)
    }

    fn interrupted(&self) -> bool {
        let Some(pid) = self
            .child
            .id()
            .and_then(|id| i32::try_from(id).ok())
            .and_then(Pid::from_raw)
        else {
            return false;
        };
        rustix::process::kill_process(pid, Signal::INT).is_ok()
    }

    pub(super) async fn discarded(mut self) {
        if let Err(error) = self.child.kill().await {
            log::warn!("camera: stopping the clip: {error}");
        }
        capture::remove_if_present(&self.unfinished).await;
    }

    pub(super) async fn ended_itself(mut self, status: ExitStatus) -> String {
        capture::remove_if_present(&self.unfinished).await;
        let complaint = match self.complaint.join_next().await {
            Some(Ok(complaint)) => complaint,
            Some(Err(_)) | None => Complaint::default(),
        };
        complaint.words(status)
    }
}
