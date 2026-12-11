use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use log::{info, warn};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdout, Command};
use whatsapp_rust::wacore::voip::h264::{AnnexBAuSplitter, au_has_idr};

use super::call_video::Video;
use crate::lock::lock;
use crate::screen::Screen;

pub(super) const FPS: u32 = 15;
const SILENT_AFTER: Duration = Duration::from_secs(5);
const READ_CHUNK: usize = 64 * 1024;
const STDERR_LINES_LOGGED: usize = 4;

struct Quality {
    width: u32,
    height: u32,
    bitrate: u32,
    usage: &'static str,
    label: &'static str,
}

const CAMERA: Quality = Quality {
    width: 960,
    height: 540,
    bitrate: 900_000,
    usage: "camera",
    label: "the camera",
};

const SCREEN: Quality = Quality {
    width: 1280,
    height: 720,
    bitrate: 1_500_000,
    usage: "screen",
    label: "the screen",
};

pub(super) struct Sending {
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "held so kill_on_drop ends the pipeline with the call; only a test reads it"
        )
    )]
    pub(super) pipeline: Child,
    pub(super) screen: Option<Screen>,
    pub(super) source: String,
    pub(super) generation: u32,
    pub(super) flowing: Arc<AtomicBool>,
}

fn pipeline_text(source: &str, quality: &Quality) -> String {
    let Quality {
        width,
        height,
        bitrate,
        usage,
        ..
    } = quality;
    format!(
        "{source} ! videoconvert ! videoscale add-borders=true ! videorate ! \
         video/x-raw,format=I420,width={width},height={height},framerate={FPS}/1,pixel-aspect-ratio=1/1 ! \
         openh264enc bitrate={bitrate} gop-size={} complexity=low rate-control=bitrate usage-type={usage} ! \
         h264parse config-interval=-1 ! video/x-h264,stream-format=byte-stream,alignment=au ! fdsink fd=1 sync=false",
        FPS * 3
    )
}

fn log_stderr(stderr: ChildStderr, label: &'static str) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut told = 0;
        while let Ok(Some(line)) = lines.next_line().await {
            if told < STDERR_LINES_LOGGED && !line.trim().is_empty() {
                warn!("{label}: {line}");
                told += 1;
            }
        }
    });
}

struct Reader {
    video: Weak<Video>,
    generation: u32,
    sharing: bool,
    flowing: Arc<AtomicBool>,
    on_note: Arc<dyn Fn(&'static str) + Send + Sync>,
    on_flow: Arc<dyn Fn() + Send + Sync>,
}

impl Reader {
    fn current(&self) -> bool {
        self.video
            .upgrade()
            .is_some_and(|video| video.generation.load(Ordering::Relaxed) == self.generation)
    }

    async fn read(
        &self,
        stdout: &mut ChildStdout,
        chunk: &mut [u8],
        pictured: bool,
    ) -> std::io::Result<usize> {
        let read = stdout.read(chunk);
        if pictured || self.sharing {
            read.await
        } else if let Ok(read) = tokio::time::timeout(SILENT_AFTER, read).await {
            read
        } else {
            warn!("the camera gave no picture in {SILENT_AFTER:?}");
            if self.current() {
                (self.on_note)("silent");
            }
            stdout.read(chunk).await
        }
    }

    fn first_picture(&self) {
        if self.current() {
            self.flowing.store(true, Ordering::Relaxed);
            (self.on_note)("");
            if !self.sharing {
                (self.on_flow)();
            }
        }
    }

    async fn run(self, mut stdout: ChildStdout) {
        let mut splitter = AnnexBAuSplitter::default();
        let mut chunk = vec![0u8; READ_CHUNK];
        let mut units = Vec::new();
        let mut pictured = false;
        loop {
            let n = match self.read(&mut stdout, &mut chunk, pictured).await {
                Ok(0) | Err(_) => {
                    if let Some(video) = self.video.upgrade() {
                        video.ended(self.generation, self.sharing, pictured);
                    }
                    break;
                }
                Ok(n) => n,
            };
            if !pictured {
                pictured = true;
                self.first_picture();
            }
            splitter.push(&chunk[..n], &mut units);
            let Some(video) = self.video.upgrade() else {
                break;
            };
            for au in units.drain(..) {
                let key = au_has_idr(&au);
                if let Some(ours) = lock(&video.ours).as_ref() {
                    ours.send(&au, key);
                }
                video.to_call.0.try_send(au).ok();
            }
        }
    }
}

fn spawn_encoder(source: &str, quality: &Quality) -> std::io::Result<Child> {
    Command::new("gst-launch-1.0")
        .arg("-q")
        .args(pipeline_text(source, quality).split_whitespace())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
}

impl Video {
    pub(super) fn launch(self: &Arc<Self>, screen: Option<Screen>, source: &str) -> bool {
        let mut slot = lock(&self.sending);
        let sharing = screen.is_some();
        if !sharing && (!self.wanted.load(Ordering::Relaxed) || self.closed.load(Ordering::Relaxed))
        {
            return false;
        }
        let quality = if sharing { SCREEN } else { CAMERA };
        let label = quality.label;
        let mut child = match spawn_encoder(source, &quality) {
            Ok(child) => child,
            Err(e) => {
                warn!("{label}: {e}");
                return false;
            }
        };
        let Some(stdout) = child.stdout.take() else {
            return false;
        };
        if let Some(stderr) = child.stderr.take() {
            log_stderr(stderr, label);
        }
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let flowing = Arc::new(AtomicBool::new(sharing));
        *slot = Some(Sending {
            pipeline: child,
            screen,
            source: source.to_owned(),
            generation,
            flowing: Arc::clone(&flowing),
        });
        drop(slot);
        info!("{label} on ({source})");
        let reader = Reader {
            video: Arc::downgrade(self),
            generation,
            sharing,
            flowing,
            on_note: Arc::clone(&self.on_note),
            on_flow: Arc::clone(&self.on_flow),
        };
        (reader.on_note)("");
        if sharing {
            (reader.on_flow)();
        }
        tokio::spawn(reader.run(stdout));
        true
    }

    fn ended(&self, generation: u32, sharing: bool, pictured: bool) {
        let mut slot = lock(&self.sending);
        if slot.as_ref().is_none_or(|now| now.generation != generation) {
            return;
        }
        let was = slot.take();
        drop(slot);
        let flowed = was
            .as_ref()
            .is_some_and(|was| was.flowing.load(Ordering::Relaxed));
        drop(was);
        if sharing {
            info!("the shared screen's stream ended");
            (self.on_note)("share-ended");
            return;
        }
        warn!("the camera's picture ended");
        if !pictured {
            (self.on_note)("silent");
        }
        if flowed {
            (self.on_flow)();
        }
        self.nudge.notify_one();
    }
}
