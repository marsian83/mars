use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use log::info;
use tokio::sync::Notify;
use whatsapp_rust::voip::VideoFrame;

use super::follow::{Keys, follow};
use super::incoming;
use super::pipe::{Pipe, pipe_paths};
use super::pipeline::Sending;
use crate::lock::lock;
use crate::screen::Screen;

pub(in crate::whatsapp) type OnGroup = Box<dyn Fn(Vec<(String, String, u8)>) + Send>;

const FRAMES_FROM_CALL_QUEUED: usize = 8;
const FRAMES_TO_CALL_QUEUED: usize = 4;

pub(in crate::whatsapp) struct Callbacks {
    pub(in crate::whatsapp) theirs_opened: Box<dyn Fn() + Send>,
    pub(in crate::whatsapp) theirs: Box<dyn Fn(u8) + Send>,
    pub(in crate::whatsapp) note: Arc<dyn Fn(&'static str) + Send + Sync>,
    pub(in crate::whatsapp) flow: Arc<dyn Fn() + Send + Sync>,
    pub(in crate::whatsapp) group: OnGroup,
}

pub(in crate::whatsapp) struct Video {
    dir: PathBuf,
    pub(super) on_note: Arc<dyn Fn(&'static str) + Send + Sync>,
    pub(super) on_flow: Arc<dyn Fn() + Send + Sync>,
    pub(super) to_call: (
        async_channel::Sender<Vec<u8>>,
        async_channel::Receiver<Vec<u8>>,
    ),
    pub(super) from_call: async_channel::Sender<VideoFrame>,
    pub(super) ours: Mutex<Option<Pipe>>,
    pub(super) sending: Mutex<Option<Sending>>,
    pub(super) generation: AtomicU32,
    pub(super) wanted: AtomicBool,
    pub(super) blocked: AtomicBool,
    pub(super) following: AtomicBool,
    pub(super) nudge: Notify,
    pub(super) closed: AtomicBool,
    pub(super) keys: Keys,
}

impl Video {
    pub(in crate::whatsapp) fn new(dir: PathBuf, callbacks: Callbacks) -> Arc<Video> {
        Self::with_keys(dir, callbacks, Keys::Switch)
    }

    pub(super) fn with_keys(dir: PathBuf, callbacks: Callbacks, keys: Keys) -> Arc<Video> {
        let (theirs_path, ours_path) = pipe_paths(&dir);
        let theirs = Pipe::open(theirs_path, Some(callbacks.theirs_opened));
        let (from_call, frames) = async_channel::bounded::<VideoFrame>(FRAMES_FROM_CALL_QUEUED);
        incoming::spawn(
            dir.clone(),
            frames,
            theirs,
            callbacks.theirs,
            callbacks.group,
        );
        Arc::new(Video {
            dir,
            on_note: callbacks.note,
            on_flow: callbacks.flow,
            to_call: async_channel::bounded(FRAMES_TO_CALL_QUEUED),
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

    pub(in crate::whatsapp) fn camera_on(self: &Arc<Self>) {
        if self.closed.load(Ordering::Relaxed) {
            return;
        }
        {
            let mut slot = lock(&self.sending);
            if slot.as_ref().is_some_and(|now| now.screen.is_some()) {
                self.generation.fetch_add(1, Ordering::Relaxed);
                *slot = None;
            }
        }
        self.wanted.store(true, Ordering::Relaxed);
        self.nudge.notify_one();
        if !self.following.swap(true, Ordering::Relaxed) {
            tokio::spawn(follow(Arc::downgrade(self)));
        }
    }

    pub(in crate::whatsapp) fn share(self: &Arc<Self>, screen: Screen) -> bool {
        self.wanted.store(false, Ordering::Relaxed);
        self.blocked.store(false, Ordering::Relaxed);
        let source = format!(
            "pipewiresrc path={} do-timestamp=true keepalive-time=500 always-copy=true",
            screen.node
        );
        self.launch(Some(screen), &source)
    }

    pub(super) fn stop_camera(&self) -> bool {
        let mut slot = lock(&self.sending);
        if slot.as_ref().is_none_or(|now| now.screen.is_some()) {
            return false;
        }
        self.generation.fetch_add(1, Ordering::Relaxed);
        *slot = None;
        true
    }

    pub(in crate::whatsapp) fn camera_off(&self) {
        self.wanted.store(false, Ordering::Relaxed);
        self.blocked.store(false, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Relaxed);
        if let Some(was) = lock(&self.sending).take() {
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

    pub(in crate::whatsapp) fn pipe_paths(&self) -> (PathBuf, PathBuf) {
        pipe_paths(&self.dir)
    }

    pub(in crate::whatsapp) fn camera(&self) -> bool {
        self.wanted.load(Ordering::Relaxed)
    }

    pub(in crate::whatsapp) fn sharing(&self) -> bool {
        lock(&self.sending)
            .as_ref()
            .is_some_and(|now| now.screen.is_some())
    }

    pub(in crate::whatsapp) fn flowing(&self) -> bool {
        lock(&self.sending)
            .as_ref()
            .is_some_and(|now| now.flowing.load(Ordering::Relaxed))
    }

    pub(in crate::whatsapp) fn blocked(&self) -> bool {
        self.blocked.load(Ordering::Relaxed)
    }

    pub(in crate::whatsapp) fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
        self.camera_off();
        lock(&self.ours).take();
        self.from_call.close();
        self.to_call.0.close();
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        self.close();
    }
}
