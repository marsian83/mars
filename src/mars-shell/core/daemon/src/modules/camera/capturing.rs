use std::future;
use std::io;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::time::SystemTime;

use jiff::Zoned;
use serde_json::{Value, json};
use tokio::task;

use super::capture::{self, CaptureError};
use super::capture_folder::Capture;
use super::clip::Clip;
use super::commands::{Answer, KEEP_ARG, ON_ARG, failed};
use super::finishing::Capturing;
use super::runner::Runner;
use crate::args;
use crate::mailbox::CmdError;

struct Ready {
    device: PathBuf,
    file: PathBuf,
}

pub(super) async fn clip_exit(clip: Option<&mut Clip>) -> io::Result<ExitStatus> {
    match clip {
        Some(clip) => clip.exited().await,
        None => future::pending().await,
    }
}

const CLIP_ITSELF: u32 = 1;

impl Runner {
    fn picture_given(&self) -> Result<PathBuf, CmdError> {
        if self.snapshot.off {
            return Err(CmdError::unavailable(
                "the camera is off (the camera key)".into(),
            ));
        }
        let camera = self
            .selected()
            .ok_or_else(|| CmdError::unavailable("there's no camera".into()))?;
        if !camera.live {
            return Err(CmdError::unavailable("the camera isn't on".into()));
        }
        Ok(camera.device.clone())
    }

    async fn ready_for(&self, capture: Capture, device: PathBuf) -> Result<Ready, CmdError> {
        let folder = self.captures.clone();
        let readied = task::spawn_blocking(move || {
            folder.made_and_pruned(SystemTime::now())?;
            Ok::<_, CaptureError>(Ready {
                file: folder.free_path(capture, &Zoned::now()),
                device,
            })
        });
        readied
            .await
            .map_err(|error| CmdError::new("internal", error.to_string()))?
            .map_err(|error| failed(&error))
    }

    pub(super) async fn snapped(&mut self) -> Result<Capturing, CmdError> {
        let device = self.picture_given()?;
        let Ready { device, file } = self.ready_for(Capture::Photo, device).await?;
        let still = capture::still_started(&device, &file).map_err(|error| failed(&error))?;
        let pid = still.id();
        let finish = Box::pin(async move {
            capture::still_finished(still, &file)
                .await
                .map_err(|error| failed(&error))?;
            Ok::<_, CmdError>(json!({"path": file}))
        });
        Ok(Capturing { pid, finish })
    }

    pub(super) async fn recorded(&mut self, args: &Value) -> Result<Answer, CmdError> {
        if args::flag(args, ON_ARG)? {
            self.clip_started().await.map(Answer::Now)
        } else {
            self.clip_ended(args::flag(args, KEEP_ARG)?).await
        }
    }

    async fn clip_started(&mut self) -> Result<Value, CmdError> {
        if self.clip.is_some() {
            return Err(CmdError::new("busy", "a clip is already recording".into()));
        }
        let device = self.picture_given()?;
        let ready = self.ready_for(Capture::Video, device).await?;
        let clip = Clip::start(&ready.device, ready.file).map_err(|error| failed(&error))?;
        self.clip = Some(clip);
        self.publish();
        Ok(json!({}))
    }

    async fn clip_ended(&mut self, keep: bool) -> Result<Answer, CmdError> {
        let clip = self
            .clip
            .take()
            .ok_or_else(|| CmdError::not_found("no clip is recording".into()))?;
        if !keep {
            clip.discarded().await;
            self.publish();
            return Ok(Answer::Now(json!({})));
        }
        self.publish();
        let pid = clip.pid();
        let finish = Box::pin(async move {
            let video = clip.finished().await.map_err(|error| failed(&error))?;
            Ok::<_, CmdError>(json!({"path": video}))
        });
        Ok(Answer::Capturing(Capturing { pid, finish }))
    }

    pub(super) async fn clip_dropped_unless_watched(&mut self) {
        let Some(clip) = self.clip.as_mut() else {
            return;
        };
        let readers = self
            .snapshot
            .cameras
            .iter()
            .find(|camera| camera.live && camera.device == clip.device())
            .filter(|_| !self.snapshot.off)
            .map(|camera| camera.readers);
        let watched = match readers {
            None => false,
            Some(readers) if readers > CLIP_ITSELF => {
                clip.others_seen = true;
                true
            }
            Some(_) => !clip.others_seen,
        };
        if watched {
            return;
        }
        if let Some(clip) = self.clip.take() {
            log::info!("camera: the viewfinder closed; the clip is dropped");
            clip.discarded().await;
        }
    }

    pub(super) async fn clip_ended_itself(&mut self, exit: io::Result<ExitStatus>) {
        let Some(clip) = self.clip.take() else {
            return;
        };
        match exit {
            Ok(status) => {
                let words = clip.ended_itself(status).await;
                log::warn!("camera: the clip stopped by itself: {words}");
            }
            Err(error) => {
                log::warn!("camera: waiting for the clip: {error}");
                clip.discarded().await;
            }
        }
        self.publish();
    }
}
