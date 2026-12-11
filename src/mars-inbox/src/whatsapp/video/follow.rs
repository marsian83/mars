use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use log::info;

use super::call_video::Video;
use crate::lock::lock;

const FOLLOW_EVERY: Duration = Duration::from_secs(1);
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_AT_MOST: Duration = Duration::from_secs(10);
const SWITCHED_OFF: &str = "/run/mars-camera/switched-off";
const DEFAULT_SOURCE: &str = "pipewiresrc do-timestamp=true";
const SELECTED_CAMERA: &str = "/run/mars-camera/selected";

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
                if Path::new(SWITCHED_OFF).exists() {
                    Key::Off
                } else {
                    Key::On
                }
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

fn selected_source() -> Option<String> {
    if let Ok(chosen) = std::env::var("MARS_INBOX_CAMERA")
        && !chosen.trim().is_empty()
    {
        return Some(chosen);
    }
    let device = std::fs::read_link(SELECTED_CAMERA).ok()?;
    Some(format!(
        "v4l2src device={} do-timestamp=true",
        device.display()
    ))
}

fn move_to_selected(video: &Arc<Video>) {
    let Some(selected) = selected_source() else {
        return;
    };
    let moved = lock(&video.sending)
        .as_ref()
        .is_some_and(|now| now.source != selected);
    if moved {
        video.launch(None, &selected);
    }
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
        let source = selected_source().unwrap_or_else(|| DEFAULT_SOURCE.to_owned());
        video.launch(None, &source);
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
            move_to_selected(&this);
        }
        tokio::select! {
            () = this.nudge.notified() => {}
            () = tokio::time::sleep(FOLLOW_EVERY) => {}
        }
    }
}
