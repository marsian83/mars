use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use log::info;

use super::call_video::Video;
use crate::lock::lock;

const FOLLOW_EVERY: Duration = Duration::from_secs(1);
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_AT_MOST: Duration = Duration::from_secs(10);
const CAMERA_KEY_SWITCH: &str = "mars-camera/switched-off";
const CAMERA_LABEL: &str = "Built-in Camera";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Key {
    On,
    Off,
}

pub(super) enum Keys {
    Switch,
    #[cfg(test)]
    Fake(Arc<std::sync::Mutex<Key>>),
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

struct Retry {
    wait: Duration,
    next_try: Instant,
}

impl Retry {
    fn reset(&mut self) {
        self.wait = RETRY_FIRST;
    }
}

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

fn should_leave(video: &Video) -> bool {
    if video.closed.load(Ordering::Relaxed) || !video.wanted.load(Ordering::Relaxed) {
        video.following.store(false, Ordering::Relaxed);
        return video.closed.load(Ordering::Relaxed)
            || !video.wanted.load(Ordering::Relaxed)
            || video.following.swap(true, Ordering::Relaxed);
    }
    false
}

fn on_key_off(video: &Video) {
    if video.stop_camera() {
        info!("the camera key switched the camera off: our picture stopped");
    }
    if !video.blocked.swap(true, Ordering::Relaxed) {
        info!("the camera is switched off (the camera key): it comes on with the key");
        (video.on_note)("off");
        (video.on_flow)();
    }
}

fn on_key_on(video: &Arc<Video>, retry: &mut Retry) {
    if video.blocked.swap(false, Ordering::Relaxed) {
        info!("the camera key switched the camera back on");
        (video.on_note)("");
        retry.next_try = Instant::now();
        retry.reset();
    }
    if video.flowing() {
        retry.reset();
    }
    let running = lock(&video.sending).is_some();
    if !running && Instant::now() >= retry.next_try {
        video.launch(None, &camera_source());
        retry.next_try = Instant::now() + retry.wait;
        retry.wait = (retry.wait * 2).min(RETRY_AT_MOST);
    }
}

pub(super) async fn follow(video: Weak<Video>) {
    let mut retry = Retry {
        wait: RETRY_FIRST,
        next_try: Instant::now(),
    };
    loop {
        let Some(this) = video.upgrade() else { return };
        if should_leave(&this) {
            return;
        }
        if this.keys.read() == Key::Off {
            on_key_off(&this);
        } else {
            on_key_on(&this, &mut retry);
        }
        tokio::select! {
            () = this.nudge.notified() => {}
            () = tokio::time::sleep(FOLLOW_EVERY) => {}
        }
    }
}
