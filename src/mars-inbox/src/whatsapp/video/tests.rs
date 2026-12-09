use std::io::{ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use whatsapp_rust::voip::VideoSource;
use whatsapp_rust::wacore::voip::h264::au_has_idr;

use super::call_video::{Callbacks, Video};
use super::endpoints::Source;
use super::follow::{Key, Keys};
use super::pipe::{O_NONBLOCK, pipe_paths};

type Frames = async_channel::Receiver<Vec<u8>>;

async fn next_frame(frames: &Frames, seconds: u64) -> Option<Vec<u8>> {
    tokio::time::timeout(Duration::from_secs(seconds), frames.recv())
        .await
        .ok()?
        .ok()
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(1500)).await;
}

fn drain(frames: &Frames) {
    while frames.try_recv().is_ok() {}
}

fn preview_start(dir: &Path, seconds: u64) -> Vec<u8> {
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

struct Rig {
    runtime_dir: PathBuf,
    notes: Arc<Mutex<Vec<&'static str>>>,
    flows: Arc<AtomicUsize>,
    key: Arc<Mutex<Key>>,
    video: Arc<Video>,
    frames: Frames,
}

impl Rig {
    fn new() -> Self {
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
        let (noted, flowed) = (Arc::clone(&notes), Arc::clone(&flows));
        let video = Video::with_keys(
            runtime_dir.clone(),
            Callbacks {
                theirs_opened: Box::new(|| {}),
                theirs: Box::new(|_| {}),
                note: Arc::new(move |note| noted.lock().unwrap().push(note)),
                flow: Arc::new(move || {
                    flowed.fetch_add(1, Ordering::Relaxed);
                }),
                group: Box::new(|_| {}),
            },
            Keys::Fake(Arc::clone(&key)),
        );
        let frames = Source(Arc::clone(&video)).frames();
        Self {
            runtime_dir,
            notes,
            flows,
            key,
            video,
            frames,
        }
    }

    fn last_note(&self) -> Option<&'static str> {
        self.notes.lock().unwrap().last().copied()
    }

    fn flow_count(&self) -> usize {
        self.flows.load(Ordering::Relaxed)
    }

    fn set_key(&self, key: Key) {
        *self.key.lock().unwrap() = key;
    }
}

async fn asked_while_switched_off_it_waits_and_says_so(rig: &Rig) {
    rig.video.camera_on();
    settle().await;
    assert!(rig.video.camera() && rig.video.blocked() && !rig.video.flowing());
    assert_eq!(rig.last_note(), Some("off"));
    assert_eq!(rig.flow_count(), 1);
    assert!(rig.frames.try_recv().is_err());
}

async fn the_key_on_brings_the_picture_by_itself(rig: &Rig) {
    rig.set_key(Key::On);
    let first = next_frame(&rig.frames, 8)
        .await
        .expect("no picture after the key came on");
    assert!(au_has_idr(&first));
    assert!(rig.video.flowing() && !rig.video.blocked());
    assert_eq!(rig.last_note(), Some(""));
    assert_eq!(rig.flow_count(), 2);
}

async fn our_picture_reaches_the_preview(rig: &Rig) {
    let preview_dir = rig.runtime_dir.clone();
    let preview = tokio::task::spawn_blocking(move || preview_start(&preview_dir, 8))
        .await
        .unwrap();
    assert!(
        preview.starts_with(&[0, 0, 0, 1]) || preview.starts_with(&[0, 0, 1]),
        "no preview: {} bytes",
        preview.len()
    );
}

async fn the_key_off_stops_the_picture_at_once(rig: &Rig) {
    rig.set_key(Key::Off);
    settle().await;
    assert!(rig.video.blocked() && !rig.video.flowing() && rig.video.camera());
    assert_eq!(rig.last_note(), Some("off"));
    assert_eq!(rig.flow_count(), 3);
    drain(&rig.frames);
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(
        rig.frames.try_recv().is_err(),
        "a picture went out with the camera switched off"
    );
}

async fn the_key_back_on_brings_it_back(rig: &Rig) {
    rig.set_key(Key::On);
    let again = next_frame(&rig.frames, 8)
        .await
        .expect("no picture after the key came back on");
    assert!(au_has_idr(&again));
}

async fn a_pipeline_that_ended_by_itself_is_started_again(rig: &Rig) {
    rig.video
        .sending
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .pipeline
        .start_kill()
        .unwrap();
    settle().await;
    drain(&rig.frames);
    let restarted = next_frame(&rig.frames, 8)
        .await
        .expect("not started again after it ended");
    assert!(au_has_idr(&restarted) || next_frame(&rig.frames, 4).await.is_some());
    assert!(rig.video.flowing());
}

async fn off_is_off_for_good_and_the_follower_leaves(rig: &Rig) {
    rig.video.camera_off();
    settle().await;
    drain(&rig.frames);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert!(rig.frames.try_recv().is_err());
    assert!(
        !rig.video.camera() && !rig.video.flowing() && !rig.video.following.load(Ordering::Relaxed)
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "runs GStreamer for about 20 s"]
async fn the_camera_follows_the_camera_key() {
    let rig = Rig::new();
    asked_while_switched_off_it_waits_and_says_so(&rig).await;
    the_key_on_brings_the_picture_by_itself(&rig).await;
    our_picture_reaches_the_preview(&rig).await;
    the_key_off_stops_the_picture_at_once(&rig).await;
    the_key_back_on_brings_it_back(&rig).await;
    a_pipeline_that_ended_by_itself_is_started_again(&rig).await;
    off_is_off_for_good_and_the_follower_leaves(&rig).await;
    rig.video.close();
    std::fs::remove_dir_all(&rig.runtime_dir).ok();
}
