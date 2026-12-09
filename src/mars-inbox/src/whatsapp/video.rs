//! Video in a call. Ours: the camera, when it's on, through GStreamer (a subprocess) into
//! H.264 the call carries as it is. Theirs: the access units as they come. Both go to the
//! shell as they travel, through two pipes it plays (in the account's runtime folder): it
//! decodes and draws them; nothing is decoded here.
//!
//! The camera is PipeWire's (the one every app is offered: mars-camera's, on this laptop),
//! or whatever GStreamer source MARS_INBOX_CAMERA names (`videotestsrc is-live=true` to
//! try it without one). Asked for while the camera key has it switched off, it waits for
//! the key, the call going on without our picture; switched off mid-call, our picture
//! stops at once and comes back with the key. A shared screen takes the camera's place (a call between two
//! people has no second picture: sharing is sending the screen as our video), larger and
//! sharper, for text to be read on a phone.

use std::fs::File;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use log::{info, warn};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::sync::Notify;

use crate::screen::Screen;
use whatsapp_rust::voip::{VideoFrame, VideoSink, VideoSource};
use whatsapp_rust::wacore::voip::h264::{AnnexBAuSplitter, au_has_idr};

/// In a group call, whose pictures are where now: (their id, the pipe, quarter turns).
pub type OnGroup = Box<dyn Fn(Vec<(String, String, u8)>) + Send>;

pub const FPS: u32 = 15;
const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;
const BITRATE: u32 = 900_000;
/// A shared screen's picture (16:10 and such fit inside it, with bars).
const SCREEN_WIDTH: u32 = 1280;
const SCREEN_HEIGHT: u32 = 720;
const SCREEN_BITRATE: u32 = 1_500_000;
const O_NONBLOCK: i32 = 0o4000;
/// A camera that gives no picture for this long is said to be silent.
const SILENT_AFTER: Duration = Duration::from_secs(5);

/// In a group call, the pictures of this many people at most are shown (each a pipe).
pub const GROUP_PICTURES: usize = 4;

/// Where the shell finds one person's picture in a group call.
fn group_pipe_path(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("call-theirs-{n}.h264"))
}

/// Where the shell finds a call's video in `dir`: (theirs, ours).
fn pipe_paths(dir: &Path) -> (PathBuf, PathBuf) {
    (dir.join("call-theirs.h264"), dir.join("call-ours.h264"))
}

/// A pipe the shell reads one video from: access units written as they come, from a thread
/// of its own (a slow reader drops frames, never holds the call up). One that opens late,
/// or after a frame was dropped, is given the last keyframe first, then waits for the next
/// keyframe before any other frame, so its decoder never starts mid-picture.
struct Pipe {
    frames: SyncSender<(Vec<u8>, bool)>,
    /// A frame was dropped on the way to the writer: it waits for the next keyframe.
    gap: Arc<AtomicBool>,
}

impl Pipe {
    fn open(path: PathBuf, on_reader: Option<Box<dyn Fn() + Send>>) -> Pipe {
        let (frames, rx) = sync_channel::<(Vec<u8>, bool)>(6);
        let gap = Arc::new(AtomicBool::new(false));
        let writer_gap = gap.clone();
        std::thread::spawn(move || write_pipe(&path, rx, on_reader, &writer_gap));
        Pipe { frames, gap }
    }

    fn send(&self, au: &[u8], key: bool) {
        if let Err(TrySendError::Full(_)) = self.frames.try_send((au.to_vec(), key)) {
            self.gap.store(true, Ordering::Relaxed);
        }
    }
}

fn write_pipe(
    path: &Path,
    rx: Receiver<(Vec<u8>, bool)>,
    on_reader: Option<Box<dyn Fn() + Send>>,
    gap: &AtomicBool,
) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if !path.exists() {
        let _ = std::process::Command::new("mkfifo").arg(path).status();
    }
    let mut out: Option<File> = None;
    let mut need_key = true;
    while let Ok((au, key)) = rx.recv() {
        if gap.swap(false, Ordering::Relaxed) {
            need_key = true; // a frame was dropped on the way here
        }
        if out.is_none() {
            // a reader there? (no reader: ENXIO, and the frame goes nowhere)
            match std::fs::OpenOptions::new()
                .write(true)
                .custom_flags(O_NONBLOCK)
                .open(path)
            {
                Ok(file) => {
                    out = Some(file);
                    need_key = true;
                    // (it starts at the next keyframe, asked for now: the frames after the
                    // last one we have need the ones in between, which it never had)
                    if let Some(callback) = &on_reader {
                        callback();
                    }
                }
                Err(_) => continue,
            }
        }
        if need_key && !key {
            continue;
        }
        need_key = false;
        if write_all(out.as_mut().unwrap(), &au).is_err() {
            out = None; // the reader went (or fell too far behind)
        }
    }
    let _ = std::fs::remove_file(path);
}

/// The whole of `data`, into a pipe that may be full a moment: retried for up to 150 ms.
fn write_all(out: &mut File, mut data: &[u8]) -> std::io::Result<()> {
    let until = Instant::now() + Duration::from_millis(150);
    while !data.is_empty() {
        match out.write(data) {
            Ok(n) => data = &data[n..],
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(3))
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// A call's video, both ways.
pub struct Video {
    /// Where its pipes are.
    dir: PathBuf,
    /// What's wrong with your camera, for the call to say: "" nothing, "off" (switched off
    /// with the camera key), "silent" (on, and no picture has come).
    on_note: Arc<dyn Fn(&'static str) + Send + Sync>,
    /// Our picture began to flow, or stopped flowing, or the camera key switched it off:
    /// what the call is told of our video may have to follow.
    on_flow: Arc<dyn Fn() + Send + Sync>,
    to_call: (
        async_channel::Sender<Vec<u8>>,
        async_channel::Receiver<Vec<u8>>,
    ),
    from_call: async_channel::Sender<VideoFrame>,
    ours: Mutex<Option<Pipe>>,
    sending: Mutex<Option<Sending>>,
    /// Which pipeline is the newest (an older one's end says nothing about this one).
    generation: AtomicU32,
    /// The camera is asked for: on, or to come on as soon as it can (the camera key switched
    /// back on, its device back after PipeWire restarted).
    wanted: AtomicBool,
    /// The camera is asked for, and the camera key has it switched off.
    blocked: AtomicBool,
    /// A task follows the camera key and the camera (see `follow`).
    following: AtomicBool,
    nudge: Notify,
    closed: AtomicBool,
    keys: Keys,
}

/// Our picture as it's being made: the pipeline, and the screen it shows (None: the camera).
struct Sending {
    _pipeline: Child,
    screen: Option<Screen>,
    generation: u32,
    /// A picture has come from it (a shared screen counts from the start: a still one may
    /// give none for a while).
    flowing: Arc<AtomicBool>,
}

impl Video {
    /// on_theirs_opened: the shell began to show their video (ask them for a keyframe);
    /// on_theirs(quarter turns): their first picture came, or their picture is to be shown
    /// turned another way (their phone turned);
    /// on_note: what's wrong with your camera changed (see `Video::on_note`); "share-ended":
    /// the shared screen's stream ended (its window closed, the portal stopped it).
    /// on_flow: see `Video::on_flow`.
    /// on_group(pictures): in a group call, whose pictures are where now, as (their id, the
    /// pipe, quarter turns), in the order they first came (GROUP_PICTURES at most).
    pub fn new(
        dir: PathBuf,
        on_theirs_opened: Box<dyn Fn() + Send>,
        on_theirs: Box<dyn Fn(u8) + Send>,
        on_note: Arc<dyn Fn(&'static str) + Send + Sync>,
        on_flow: Arc<dyn Fn() + Send + Sync>,
        on_group: OnGroup,
    ) -> Arc<Video> {
        Self::with_keys(
            dir,
            on_theirs_opened,
            on_theirs,
            on_note,
            on_flow,
            on_group,
            Keys::Switch,
        )
    }

    fn with_keys(
        dir: PathBuf,
        on_theirs_opened: Box<dyn Fn() + Send>,
        on_theirs: Box<dyn Fn(u8) + Send>,
        on_note: Arc<dyn Fn(&'static str) + Send + Sync>,
        on_flow: Arc<dyn Fn() + Send + Sync>,
        on_group: OnGroup,
        keys: Keys,
    ) -> Arc<Video> {
        let (theirs_path, ours_path) = pipe_paths(&dir);
        let group_dir = dir.clone();
        let theirs = Pipe::open(theirs_path, Some(on_theirs_opened));
        let (from_call, incoming) = async_channel::bounded::<VideoFrame>(8);
        tokio::spawn(async move {
            let mut turned = None;
            // a group call's: one pipe each (one decoder can't take two people's pictures)
            let mut people: Vec<(String, Pipe, u8, String)> = Vec::new();
            while let Ok(frame) = incoming.recv().await {
                if let Some(sender) = frame.sender.as_ref() {
                    let who = sender.to_non_ad_string();
                    let at = match people.iter().position(|(id, ..)| *id == who) {
                        Some(at) => at,
                        None if people.len() < GROUP_PICTURES => {
                            let path = group_pipe_path(&group_dir, people.len());
                            let shown = path.to_string_lossy().into_owned();
                            people.push((
                                who.clone(),
                                Pipe::open(path, None),
                                frame.orientation,
                                shown,
                            ));
                            info!("a picture in the group call: {who}");
                            on_group(
                                people
                                    .iter()
                                    .map(|(id, _, t, path)| (id.clone(), path.clone(), *t))
                                    .collect(),
                            );
                            people.len() - 1
                        }
                        None => continue, // (more than are shown)
                    };
                    if people[at].2 != frame.orientation {
                        people[at].2 = frame.orientation;
                        on_group(
                            people
                                .iter()
                                .map(|(id, _, t, path)| (id.clone(), path.clone(), *t))
                                .collect(),
                        );
                    }
                    people[at].1.send(&frame.data, frame.keyframe);
                    continue;
                }
                if turned != Some(frame.orientation) {
                    turned = Some(frame.orientation);
                    info!("their picture: turned {}", frame.orientation);
                    on_theirs(frame.orientation);
                }
                theirs.send(&frame.data, frame.keyframe);
            }
        });
        Arc::new(Video {
            dir,
            on_note,
            on_flow,
            to_call: async_channel::bounded(4),
            from_call,
            ours: Mutex::new(Some(Pipe::open(ours_path, None))),
            sending: Mutex::new(None),
            generation: AtomicU32::new(0),
            wanted: AtomicBool::new(false),
            blocked: AtomicBool::new(false),
            following: AtomicBool::new(false),
            nudge: Notify::new(),
            closed: AtomicBool::new(false),
            keys,
        })
    }

    /// The camera asked for (a shared screen it replaces): on now if it can be, else as soon
    /// as it can (switched back on with the camera key, say), as a phone's camera comes back
    /// to a call. The call goes on without our picture meanwhile.
    pub fn camera_on(self: &Arc<Self>) {
        if self.closed.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut slot = self.sending.lock().unwrap();
            if slot.as_ref().is_some_and(|now| now.screen.is_some()) {
                self.generation.fetch_add(1, Ordering::Relaxed);
                *slot = None; // (the screen stops: killed as it's dropped)
            }
        }
        self.wanted.store(true, Ordering::Relaxed);
        self.nudge.notify_one();
        if !self.following.swap(true, Ordering::Relaxed) {
            tokio::spawn(follow(Arc::downgrade(self)));
        }
    }

    /// The screen (or window) chosen in the portal, in the camera's place. false: it can't be.
    pub fn share(self: &Arc<Self>, screen: Screen) -> bool {
        self.wanted.store(false, Ordering::Relaxed);
        self.blocked.store(false, Ordering::Relaxed);
        let source = format!(
            "pipewiresrc path={} do-timestamp=true keepalive-time=500 always-copy=true",
            screen.node
        );
        self.launch(Some(screen), source)
    }

    /// A pipeline making our picture from `source`: the screen's, or (None) the camera's.
    /// false: it couldn't be started, or the camera is no longer wanted.
    fn launch(self: &Arc<Self>, screen: Option<Screen>, source: String) -> bool {
        let mut slot = self.sending.lock().unwrap();
        let sharing = screen.is_some();
        if !sharing && (!self.wanted.load(Ordering::Relaxed) || self.closed.load(Ordering::Relaxed))
        {
            return false;
        }
        let (width, height, bitrate, usage) = if sharing {
            (SCREEN_WIDTH, SCREEN_HEIGHT, SCREEN_BITRATE, "screen")
        } else {
            (WIDTH, HEIGHT, BITRATE, "camera")
        };
        let what = if sharing { "the screen" } else { "the camera" };
        let pipeline = format!(
            "{source} ! videoconvert ! videoscale add-borders=true ! videorate ! \
             video/x-raw,format=I420,width={width},height={height},framerate={FPS}/1,pixel-aspect-ratio=1/1 ! \
             openh264enc bitrate={bitrate} gop-size={} complexity=low rate-control=bitrate usage-type={usage} ! \
             h264parse config-interval=-1 ! video/x-h264,stream-format=byte-stream,alignment=au ! fdsink fd=1 sync=false",
            FPS * 3
        );
        let child = Command::new("gst-launch-1.0")
            .arg("-q")
            .args(pipeline.split_whitespace())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn();
        let mut child = match child {
            Ok(child) => child,
            Err(e) => {
                warn!("{what}: {e}");
                return false;
            }
        };
        let Some(mut stdout) = child.stdout.take() else {
            return false;
        };
        // what GStreamer says went wrong, into the log (its first few lines)
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(async move {
                use tokio::io::AsyncBufReadExt;
                let mut lines = tokio::io::BufReader::new(stderr).lines();
                let mut told = 0;
                while let Ok(Some(line)) = lines.next_line().await {
                    if told < 4 && !line.trim().is_empty() {
                        warn!("{what}: {line}");
                        told += 1;
                    }
                }
            });
        }
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let flowing = Arc::new(AtomicBool::new(sharing));
        *slot = Some(Sending {
            _pipeline: child,
            screen,
            generation,
            flowing: flowing.clone(),
        }); // (the one before stops: killed as it's dropped)
        drop(slot);
        info!("{what} on ({source})");
        let video: Weak<Video> = Arc::downgrade(self);
        let (on_note, on_flow) = (self.on_note.clone(), self.on_flow.clone());
        on_note("");
        if sharing {
            on_flow();
        }
        tokio::spawn(async move {
            let current = |video: &Weak<Video>| {
                video
                    .upgrade()
                    .is_some_and(|v| v.generation.load(Ordering::Relaxed) == generation)
            };
            let mut splitter = AnnexBAuSplitter::default();
            let mut chunk = vec![0u8; 64 * 1024];
            let mut units = Vec::new();
            let mut pictured = false;
            loop {
                // the first picture: a camera that gives none in a while is said to be silent
                // (a driver that didn't start: the call goes on, saying so); a still screen
                // may give none, and is fine
                let read = stdout.read(&mut chunk);
                let n = if pictured || sharing {
                    read.await
                } else {
                    match tokio::time::timeout(SILENT_AFTER, read).await {
                        Ok(read) => read,
                        Err(_) => {
                            warn!("the camera gave no picture in {SILENT_AFTER:?}");
                            if current(&video) {
                                on_note("silent");
                            }
                            stdout.read(&mut chunk).await
                        }
                    }
                };
                let n = match n {
                    Ok(0) | Err(_) => {
                        if let Some(video) = video.upgrade() {
                            video.ended(generation, sharing, pictured);
                        }
                        break;
                    }
                    Ok(n) => n,
                };
                if !pictured {
                    pictured = true;
                    if current(&video) {
                        flowing.store(true, Ordering::Relaxed);
                        on_note("");
                        if !sharing {
                            on_flow();
                        }
                    }
                }
                splitter.push(&chunk[..n], &mut units);
                let Some(video) = video.upgrade() else { break };
                for au in units.drain(..) {
                    let key = au_has_idr(&au);
                    if let Some(ours) = video.ours.lock().unwrap().as_ref() {
                        ours.send(&au, key);
                    }
                    let _ = video.to_call.0.try_send(au); // (a full queue: this frame is dropped)
                }
            }
        });
        true
    }

    /// The pipeline of `generation` ended by itself. A camera's is started again by
    /// `follow` while the camera is still wanted (PipeWire restarting takes the camera away
    /// a moment).
    fn ended(&self, generation: u32, sharing: bool, pictured: bool) {
        let mut slot = self.sending.lock().unwrap();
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
            (self.on_note)("silent"); // (it stopped before a single picture)
        }
        if flowed {
            (self.on_flow)();
        }
        self.nudge.notify_one();
    }

    /// The camera's pipeline stopped (the camera still wanted): the camera key switched it off.
    fn stop_camera(&self) -> bool {
        let mut slot = self.sending.lock().unwrap();
        if !slot.as_ref().is_some_and(|now| now.screen.is_none()) {
            return false;
        }
        self.generation.fetch_add(1, Ordering::Relaxed);
        *slot = None;
        true
    }

    /// Our picture off: the camera's (asked for or not yet on), or the shared screen's.
    pub fn camera_off(&self) {
        self.wanted.store(false, Ordering::Relaxed);
        self.blocked.store(false, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Relaxed);
        if let Some(was) = self.sending.lock().unwrap().take() {
            info!(
                "{} off",
                if was.screen.is_some() {
                    "screen sharing"
                } else {
                    "camera"
                }
            );
        }
        self.nudge.notify_one();
        (self.on_note)("");
    }

    /// The camera is asked for (on, or waiting to come on), not a shared screen.
    /// Where the shell finds this call's video: (theirs, ours).
    pub fn pipe_paths(&self) -> (PathBuf, PathBuf) {
        pipe_paths(&self.dir)
    }

    pub fn camera(&self) -> bool {
        self.wanted.load(Ordering::Relaxed)
    }

    /// A screen is being shared.
    pub fn sharing(&self) -> bool {
        self.sending
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|now| now.screen.is_some())
    }

    /// Our picture is flowing: the camera's (a picture has come), or a shared screen's.
    pub fn flowing(&self) -> bool {
        self.sending
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|now| now.flowing.load(Ordering::Relaxed))
    }

    /// The camera is asked for, and the camera key has it switched off.
    pub fn blocked(&self) -> bool {
        self.blocked.load(Ordering::Relaxed)
    }

    /// The call is over: the camera off, and both pipes let go of (the library may hold on
    /// to its ends of this a while yet).
    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        self.camera_off();
        self.ours.lock().unwrap().take();
        self.from_call.close();
        self.to_call.0.close();
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        self.close();
    }
}

/// How often the camera key is looked at while the camera is wanted.
const FOLLOW_EVERY: Duration = Duration::from_secs(1);
/// A camera pipeline that ended is started again after this, doubling up to RETRY_AT_MOST
/// while it keeps ending before a picture.
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_AT_MOST: Duration = Duration::from_secs(10);

/// While the camera is wanted: the camera key followed (switched off, our picture stops at
/// once; back on, it starts again), and a camera pipeline that ended started again.
async fn follow(video: Weak<Video>) {
    let mut retry = RETRY_FIRST;
    let mut next_try = Instant::now();
    loop {
        let Some(this) = video.upgrade() else { return };
        if this.closed.load(Ordering::Relaxed) || !this.wanted.load(Ordering::Relaxed) {
            this.following.store(false, Ordering::Relaxed);
            // (asked for again just as this was leaving: stay)
            if this.closed.load(Ordering::Relaxed)
                || !this.wanted.load(Ordering::Relaxed)
                || this.following.swap(true, Ordering::Relaxed)
            {
                return;
            }
        }
        if this.keys.read() == Key::Off {
            if this.stop_camera() {
                info!("the camera key switched the camera off: our picture stopped");
            }
            if !this.blocked.swap(true, Ordering::Relaxed) {
                info!("the camera is switched off (the camera key): it comes on with the key");
                (this.on_note)("off");
                (this.on_flow)();
            }
        } else {
            if this.blocked.swap(false, Ordering::Relaxed) {
                info!("the camera key switched the camera back on");
                (this.on_note)("");
                next_try = Instant::now();
                retry = RETRY_FIRST;
            }
            if this.flowing() {
                retry = RETRY_FIRST;
            }
            let running = this.sending.lock().unwrap().is_some();
            if !running && Instant::now() >= next_try {
                this.launch(None, camera_source());
                next_try = Instant::now() + retry;
                retry = (retry * 2).min(RETRY_AT_MOST);
            }
        }
        tokio::select! {
            () = this.nudge.notified() => {}
            () = tokio::time::sleep(FOLLOW_EVERY) => {}
        }
    }
}

/// The camera key's switch: a file in mars-camera's runtime folder (src/mars-camera), there
/// while the camera is switched off. mars-toggle-camera makes and removes it; mars-camera
/// gives every app black meanwhile. A laptop without the key never has the file.
const CAMERA_KEY_SWITCH: &str = "mars-camera/switched-off";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Key {
    On,
    Off,
}

/// Where the camera key is read.
enum Keys {
    Switch,
    #[cfg(test)]
    Fake(Arc<Mutex<Key>>),
}

impl Keys {
    fn read(&self) -> Key {
        match self {
            Keys::Switch => {
                let switched_off = std::env::var_os("XDG_RUNTIME_DIR")
                    .is_some_and(|runtime| Path::new(&runtime).join(CAMERA_KEY_SWITCH).exists());
                if switched_off { Key::Off } else { Key::On }
            }
            #[cfg(test)]
            Keys::Fake(key) => *key.lock().unwrap(),
        }
    }
}

/// mars-camera's loopback device (root/etc/modprobe.d/mars-camera.conf names it).
const CAMERA_LABEL: &str = "Built-in Camera";

/// The GStreamer source the camera is read from: mars-camera's device read directly where
/// there is one (PipeWire's node for it offers a format the loopback then refuses, -22),
/// PipeWire's default camera otherwise.
fn camera_source() -> String {
    if let Ok(chosen) = std::env::var("MARS_INBOX_CAMERA")
        && !chosen.trim().is_empty()
    {
        return chosen;
    }
    match loopback_camera() {
        Some(device) => format!("v4l2src device={} do-timestamp=true", device.display()),
        None => "pipewiresrc do-timestamp=true".to_string(),
    }
}

fn loopback_camera() -> Option<PathBuf> {
    std::fs::read_dir("/sys/class/video4linux")
        .ok()?
        .flatten()
        .find_map(|entry| {
            let name = std::fs::read_to_string(entry.path().join("name")).ok()?;
            (name.trim() == CAMERA_LABEL).then(|| Path::new("/dev").join(entry.file_name()))
        })
}

/// What the call reads our video from.
#[derive(Clone)]
pub struct Source(pub Arc<Video>);

impl VideoSource for Source {
    fn frames(&self) -> async_channel::Receiver<Vec<u8>> {
        self.0.to_call.1.clone()
    }

    fn rtp_timestamp_stride(&self) -> u32 {
        90_000 / FPS
    }
}

/// Where the call puts their video.
#[derive(Clone)]
pub struct Sink(pub Arc<Video>);

impl VideoSink for Sink {
    fn playout(&self) -> async_channel::Sender<VideoFrame> {
        self.0.from_call.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// Waits up to `seconds` for our next access unit to the call.
    async fn next_frame(
        frames: &async_channel::Receiver<Vec<u8>>,
        seconds: u64,
    ) -> Option<Vec<u8>> {
        tokio::time::timeout(Duration::from_secs(seconds), frames.recv())
            .await
            .ok()?
            .ok()
    }

    async fn settle() {
        tokio::time::sleep(Duration::from_millis(1500)).await;
    }

    fn drain(frames: &async_channel::Receiver<Vec<u8>>) {
        while frames.try_recv().is_ok() {}
    }

    /// Reads the start of what our own picture's pipe gives the shell (to show us ourselves),
    /// opened as the shell opens it, for up to `seconds`.
    fn preview_start(dir: &Path, seconds: u64) -> Vec<u8> {
        use std::io::Read;
        let path = pipe_paths(dir).1;
        let mut pipe = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(O_NONBLOCK)
            .open(&path)
            .expect("no preview pipe");
        let until = Instant::now() + Duration::from_secs(seconds);
        let mut got = Vec::new();
        let mut chunk = [0u8; 4096];
        while got.len() < 64 && Instant::now() < until {
            match pipe.read(&mut chunk) {
                Ok(n) => got.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) => panic!("reading the preview: {e}"),
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        got
    }

    /// The camera key followed through a call, with GStreamer's test picture for a camera
    /// (needs gst-launch-1.0 with openh264enc): `cargo test -- --ignored camera_key`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "runs GStreamer for about 20 s"]
    async fn the_camera_follows_the_camera_key() {
        let runtime_dir =
            std::env::temp_dir().join(format!("mars-inbox-test-{}", std::process::id()));
        std::fs::create_dir_all(&runtime_dir).unwrap();
        // SAFETY: set before anything here reads the environment; this test runs alone (ignored)
        unsafe {
            std::env::set_var("MARS_INBOX_CAMERA", "videotestsrc is-live=true");
        }
        let notes = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let flows = Arc::new(AtomicUsize::new(0));
        let key = Arc::new(Mutex::new(Key::Off));
        let (noted, flowed) = (notes.clone(), flows.clone());
        let video = Video::with_keys(
            runtime_dir.clone(),
            Box::new(|| {}),
            Box::new(|_| {}),
            Arc::new(move |note| noted.lock().unwrap().push(note)),
            Arc::new(move || {
                flowed.fetch_add(1, Ordering::Relaxed);
            }),
            Box::new(|_| {}),
            Keys::Fake(key.clone()),
        );
        let frames = Source(video.clone()).frames();
        let last_note = || notes.lock().unwrap().last().copied();

        // asked for while switched off: it waits, saying so, and nothing is sent
        video.camera_on();
        settle().await;
        assert!(video.camera() && video.blocked() && !video.flowing());
        assert_eq!(last_note(), Some("off"));
        assert_eq!(flows.load(Ordering::Relaxed), 1);
        assert!(frames.try_recv().is_err());

        // the key on: the picture comes by itself, a keyframe first
        *key.lock().unwrap() = Key::On;
        let first = next_frame(&frames, 8)
            .await
            .expect("no picture after the key came on");
        assert!(au_has_idr(&first));
        assert!(video.flowing() && !video.blocked());
        assert_eq!(last_note(), Some(""));
        assert_eq!(flows.load(Ordering::Relaxed), 2);

        // our own picture reaches the shell's preview whether or not the call is told of it
        let preview_dir = runtime_dir.clone();
        let preview = tokio::task::spawn_blocking(move || preview_start(&preview_dir, 8))
            .await
            .unwrap();
        assert!(
            preview.starts_with(&[0, 0, 0, 1]) || preview.starts_with(&[0, 0, 1]),
            "no preview: {} bytes",
            preview.len()
        );

        // the key off mid-call: the picture stops at once
        *key.lock().unwrap() = Key::Off;
        settle().await;
        assert!(video.blocked() && !video.flowing() && video.camera());
        assert_eq!(last_note(), Some("off"));
        assert_eq!(flows.load(Ordering::Relaxed), 3);
        drain(&frames);
        tokio::time::sleep(Duration::from_millis(800)).await;
        assert!(
            frames.try_recv().is_err(),
            "a picture went out with the camera switched off"
        );

        // back on: back
        *key.lock().unwrap() = Key::On;
        let again = next_frame(&frames, 8)
            .await
            .expect("no picture after the key came back on");
        assert!(au_has_idr(&again));

        // the pipeline ended by itself (the camera taken away a moment): started again
        video
            .sending
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            ._pipeline
            .start_kill()
            .unwrap();
        settle().await;
        drain(&frames);
        let restarted = next_frame(&frames, 8)
            .await
            .expect("not started again after it ended");
        assert!(au_has_idr(&restarted) || next_frame(&frames, 4).await.is_some());
        assert!(video.flowing());

        // off: off for good, and the follower leaves
        video.camera_off();
        settle().await;
        drain(&frames);
        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(frames.try_recv().is_err());
        assert!(!video.camera() && !video.flowing() && !video.following.load(Ordering::Relaxed));

        video.close();
        let _ = std::fs::remove_dir_all(&runtime_dir);
    }
}
