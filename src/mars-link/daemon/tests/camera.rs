#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;

use mars_link_camera::feed::FeedReader;
use mars_link_camera::feed::FromMonitor;
use mars_link_camera::feed::ToMonitor;
use mars_link_camera::record::CameraFrame;
use mars_link_proto::Identity;
use mars_link_proto::PairingCode;
use mars_link_proto::RecordReader;
use mars_link_proto::Session;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::net::UnixListener;
use tokio::net::UnixStream;
use tokio::time;
use zbus::Proxy;

mod common;

use common::Running;
use common::WAIT;
use common::announce_and_be_dialled;
use common::identity_dialled_by;
use common::link_proxy;
use common::pair;
use common::read_record;
use common::send_packet;
use common::wait_until_linked;

type CameraRow = (String, String, String, String, Vec<String>);

const QUIET_FOR: Duration = Duration::from_millis(500);

fn feed_dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "mars-link-camera-test-{name}-{}",
        std::process::id()
    ))
}

fn start(name: &str, feed: Option<&PathBuf>) -> (Running, String) {
    common::spawn(
        &format!("mars-link-camera-{name}-{}", std::process::id()),
        |daemon, state| {
            daemon.arg("--state").arg(state);
            if let Some(feed) = feed {
                daemon.env("MARS_LINK_CAMERA_FEED", feed);
            }
        },
    )
}

struct Monitor {
    stream: UnixStream,
    reader: FeedReader,
}

impl Monitor {
    async fn heard(&mut self) -> ToMonitor {
        let mut buffer = [0; 4096];
        loop {
            if let Some((kind, payload)) = self.reader.next_message().unwrap() {
                return ToMonitor::read(kind, payload).unwrap();
            }
            let read = time::timeout(WAIT, self.stream.read(&mut buffer))
                .await
                .unwrap()
                .unwrap();
            assert!(read > 0, "the daemon closed the feed");
            self.reader.push(&buffer[..read]);
        }
    }

    async fn tell(&mut self, message: FromMonitor) {
        self.stream.write_all(&message.message()).await.unwrap();
    }

    async fn drain(&mut self) {
        let mut buffer = vec![0; 65536];
        while let Ok(read) = time::timeout(QUIET_FOR, self.stream.read(&mut buffer)).await {
            let read = read.unwrap();
            assert!(read > 0, "the daemon closed the feed");
            self.reader.push(&buffer[..read]);
            while self.reader.next_message().unwrap().is_some() {}
        }
    }
}

struct Device {
    key: String,
    stream: TcpStream,
    records: RecordReader,
    session: Session,
}

impl Device {
    async fn next_packet(&mut self) -> Value {
        let record = read_record(&mut self.stream, &mut self.records).await;
        let message = self.session.opener.open(&record).unwrap().unwrap();
        serde_json::from_slice(&message).unwrap()
    }

    async fn packet(&mut self, kind: &str) -> Value {
        loop {
            let packet = self.next_packet().await;
            if packet["type"] == kind {
                return packet["body"].clone();
            }
        }
    }

    async fn kinds_before_capabilities(&mut self) -> Vec<String> {
        self.send("mars.capabilities", json!({})).await;
        let mut kinds = Vec::new();
        loop {
            let packet = self.next_packet().await;
            let kind = packet["type"].as_str().unwrap().to_owned();
            if kind == "mars.capabilities" {
                return kinds;
            }
            kinds.push(kind);
        }
    }

    async fn send(&mut self, kind: &str, body: Value) {
        send_packet(&mut self.stream, &mut self.session.sealer, kind, body).await;
    }

    async fn send_record(&mut self, message: &[u8]) {
        let sealed = self.session.sealer.seal(message);
        self.stream.write_all(&sealed).await.unwrap();
    }
}

async fn linked_device(proxy: &Proxy<'_>) -> Device {
    let code: String = proxy.call("StartPairing", &()).await.unwrap();
    let laptop = code.parse::<PairingCode>().unwrap().laptop;
    let _: () = proxy.call("CancelPairing", &()).await.unwrap();
    let device = identity_dialled_by(&laptop);
    let key = device.public().to_string();
    let (code, paired) = pair(proxy, &device).await;
    let (stream, records, session) = announce_and_be_dialled(&device, &code, &paired).await;
    wait_until_linked(proxy).await;
    Device {
        key,
        stream,
        records,
        session,
    }
}

async fn cameras_once(proxy: &Proxy<'_>, wanted: impl Fn(&[CameraRow]) -> bool) -> Vec<CameraRow> {
    for _ in 0..100 {
        let rows: Vec<CameraRow> = proxy.call("Cameras", &()).await.unwrap();
        if wanted(&rows) {
            return rows;
        }
        time::sleep(Duration::from_millis(50)).await;
    }
    panic!("Cameras never showed what was told");
}

fn lenses() -> Vec<String> {
    vec!["back".to_owned(), "front".to_owned()]
}

async fn open_feed(path: &Path, listener: &UnixListener) -> Monitor {
    assert!(path.exists());
    let (stream, _) = time::timeout(WAIT, listener.accept())
        .await
        .unwrap()
        .unwrap();
    Monitor {
        stream,
        reader: FeedReader::default(),
    }
}

async fn check_capabilities(device: &mut Device) {
    device.send("mars.capabilities", json!({})).await;
    let answer = device.packet("mars.capabilities").await;
    let heard = |side: &str, kind: &str| answer[side].as_array().unwrap().contains(&json!(kind));
    assert!(heard("incomingCapabilities", "mars.camera.state"));
    for kind in ["start", "stop", "keyframe", "ack"] {
        assert!(heard(
            "outgoingCapabilities",
            &format!("mars.camera.{kind}")
        ));
    }
}

async fn tell_state(device: &mut Device, state: &str) {
    let body = json!({"state": state, "lenses": ["back", "front"]});
    device.send("mars.camera.state", body).await;
}

fn row(key: &str, state: &str, lens: &str) -> CameraRow {
    let (key, state, lens) = (key.to_owned(), state.to_owned(), lens.to_owned());
    (key, state, String::new(), lens, lenses())
}

async fn choose_the_back_lens(proxy: &Proxy<'_>, key: &str) {
    let _: () = proxy.call("SetCameraLens", &(key, "back")).await.unwrap();
    let back = row(key, "ready", "back");
    cameras_once(proxy, |rows| rows == [back.clone()]).await;
    let refused = proxy
        .call::<_, _, ()>("SetCameraLens", &(key, "side"))
        .await;
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("there is no side camera")
    );
}

async fn withhold_and_offer_again(proxy: &Proxy<'_>, monitor: &mut Monitor, device: &Device) {
    let key = device.key.clone();
    let _: () = proxy
        .call("SetCameraOffered", &(&key, false))
        .await
        .unwrap();
    assert_eq!(monitor.heard().await, ToMonitor::Gone { key: key.clone() });
    let withheld = row(&key, "withheld", "back");
    cameras_once(proxy, |rows| rows == [withheld.clone()]).await;
    let _: () = proxy.call("SetCameraOffered", &(&key, true)).await.unwrap();
    let offer = ToMonitor::Offer {
        key: key.clone(),
        name: "Test tablet".to_owned(),
        lenses: lenses(),
    };
    assert_eq!(monitor.heard().await, offer);
    let ready = row(&key, "ready", "back");
    cameras_once(proxy, |rows| rows == [ready.clone()]).await;
}

async fn stream_fifteen_frames(device: &mut Device, monitor: &mut Monitor) {
    let mut sent = Vec::new();
    for number in 1..=15_u32 {
        let access_unit: Vec<u8> = [0, 0, 0, 1]
            .into_iter()
            .chain((0..number * 97).map(|at| u8::try_from(at % 251).unwrap()))
            .collect();
        let frame = CameraFrame {
            keyframe: number == 1,
            rotation: 90,
            frame: number + 100,
            captured_us: 1_000_000 + u64::from(number) * 33_333,
        };
        device.send_record(&frame.message(&access_unit)).await;
        sent.push(ToMonitor::Frame {
            key: device.key.clone(),
            keyframe: frame.keyframe,
            rotation: 90,
            captured_us: frame.captured_us,
            access_unit,
        });
    }
    for expected in sent {
        assert_eq!(monitor.heard().await, expected);
    }
    assert_eq!(
        device.packet("mars.camera.ack").await,
        json!({"frame": 115})
    );
}

fn captured(number: u32) -> u64 {
    1_000_000 + u64::from(number) * 33_333
}

async fn send_frame(device: &mut Device, number: u32, keyframe: bool, size: usize) {
    let access_unit: Vec<u8> = [0, 0, 0, 1]
        .into_iter()
        .chain((0..size).map(|at| u8::try_from(at % 251).unwrap()))
        .collect();
    let frame = CameraFrame {
        keyframe,
        rotation: 0,
        frame: number,
        captured_us: captured(number),
    };
    device.send_record(&frame.message(&access_unit)).await;
}

fn offer(key: &str) -> ToMonitor {
    ToMonitor::Offer {
        key: key.to_owned(),
        name: "Test tablet".to_owned(),
        lenses: lenses(),
    }
}

struct Rig {
    _running: Running,
    dir: PathBuf,
    path: PathBuf,
    listener: UnixListener,
    proxy: Proxy<'static>,
    device: Device,
}

impl Drop for Rig {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

async fn rig(name: &str) -> (Rig, Monitor) {
    let dir = feed_dir(name);
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("feed");
    let listener = UnixListener::bind(&path).unwrap();
    let (running, address) = start(name, Some(&path));
    let monitor = open_feed(&path, &listener).await;
    let proxy = link_proxy(&address).await;
    let device = linked_device(&proxy).await;
    let rig = Rig {
        _running: running,
        dir,
        path,
        listener,
        proxy,
        device,
    };
    (rig, monitor)
}

async fn start_streaming(rig: &mut Rig, monitor: &mut Monitor) {
    let key = rig.device.key.clone();
    tell_state(&mut rig.device, "idle").await;
    assert_eq!(monitor.heard().await, offer(&key));
    monitor.tell(FromMonitor::Want { on: true, key }).await;
    assert_eq!(
        rig.device.packet("mars.camera.start").await["lens"],
        "front"
    );
    tell_state(&mut rig.device, "streaming").await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_camera_withheld_while_it_streams_stops_and_starts_only_on_a_new_want() {
    let (mut rig, mut monitor) = rig("withheld").await;
    start_streaming(&mut rig, &mut monitor).await;
    let key = rig.device.key.clone();
    let _: () = rig
        .proxy
        .call("SetCameraOffered", &(&key, false))
        .await
        .unwrap();
    assert_eq!(monitor.heard().await, ToMonitor::Gone { key: key.clone() });
    assert_eq!(rig.device.packet("mars.camera.stop").await, json!({}));
    send_frame(&mut rig.device, 1, true, 64).await;
    let _: () = rig
        .proxy
        .call("SetCameraOffered", &(&key, true))
        .await
        .unwrap();
    assert_eq!(monitor.heard().await, offer(&key));
    let kinds = rig.device.kinds_before_capabilities().await;
    assert!(!kinds.iter().any(|kind| kind == "mars.camera.start"));
    monitor.tell(FromMonitor::Want { on: true, key }).await;
    assert_eq!(
        rig.device.packet("mars.camera.start").await["lens"],
        "front"
    );
}

#[tokio::test(flavor = "current_thread")]
async fn a_feed_that_closes_as_it_opens_is_opened_again_later_and_later() {
    let (mut rig, monitor) = rig("closing").await;
    drop(monitor);
    tell_state(&mut rig.device, "idle").await;
    let (first, _) = time::timeout(WAIT, rig.listener.accept())
        .await
        .unwrap()
        .unwrap();
    drop(first);
    let began = Instant::now();
    let window = Duration::from_millis(3500);
    let mut opened = 1;
    while let Ok(accepted) = time::timeout(
        window.saturating_sub(began.elapsed()),
        rig.listener.accept(),
    )
    .await
    {
        drop(accepted.unwrap());
        opened += 1;
    }
    assert!((2..=4).contains(&opened), "opened {opened} times in 3.5 s");
    let mut monitor = open_feed(&rig.path, &rig.listener).await;
    assert_eq!(monitor.heard().await, offer(&rig.device.key));
}

#[tokio::test(flavor = "current_thread")]
async fn frames_the_feed_cannot_take_are_dropped_until_a_keyframe_asked_again() {
    let (mut rig, mut monitor) = rig("full").await;
    start_streaming(&mut rig, &mut monitor).await;
    for number in 1..=120 {
        send_frame(&mut rig.device, number, number == 1, 32 * 1024).await;
    }
    assert_eq!(rig.device.packet("mars.camera.keyframe").await, json!({}));
    monitor.drain().await;
    rig.device.kinds_before_capabilities().await;
    time::sleep(Duration::from_millis(1100)).await;
    send_frame(&mut rig.device, 121, false, 64).await;
    assert_eq!(rig.device.packet("mars.camera.keyframe").await, json!({}));
    send_frame(&mut rig.device, 122, true, 64).await;
    let ToMonitor::Frame {
        keyframe,
        captured_us,
        ..
    } = monitor.heard().await
    else {
        panic!("the feed heard something other than a frame");
    };
    assert!(keyframe);
    assert_eq!(captured_us, captured(122));
}

#[tokio::test(flavor = "current_thread")]
async fn a_phone_camera_reaches_the_monitor_only_while_it_is_wanted() {
    let dir = feed_dir("feed");
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("feed");
    let listener = UnixListener::bind(&path).unwrap();
    let (_running, address) = start("feed", Some(&path));
    let mut monitor = open_feed(&path, &listener).await;
    let proxy = link_proxy(&address).await;
    let mut device = linked_device(&proxy).await;
    let key = device.key.clone();
    check_capabilities(&mut device).await;

    tell_state(&mut device, "idle").await;
    let offer = ToMonitor::Offer {
        key: key.clone(),
        name: "Test tablet".to_owned(),
        lenses: lenses(),
    };
    assert_eq!(monitor.heard().await, offer);
    let ready = row(&key, "ready", "front");
    cameras_once(&proxy, |rows| rows == [ready.clone()]).await;
    choose_the_back_lens(&proxy, &key).await;

    let (on, key) = (true, key.clone());
    monitor.tell(FromMonitor::Want { on, key }).await;
    let start = device.packet("mars.camera.start").await;
    assert_eq!(
        start,
        json!({"lens": "back", "width": 1920, "height": 1080, "fps": 30})
    );
    cameras_once(&proxy, |rows| rows[0].1 == "starting").await;
    tell_state(&mut device, "streaming").await;
    stream_fifteen_frames(&mut device, &mut monitor).await;
    cameras_once(&proxy, |rows| rows[0].1 == "on").await;
    let key = device.key.clone();
    monitor.tell(FromMonitor::Keyframe { key }).await;
    assert_eq!(device.packet("mars.camera.keyframe").await, json!({}));
    let (on, key) = (false, device.key.clone());
    monitor.tell(FromMonitor::Want { on, key }).await;
    assert_eq!(device.packet("mars.camera.stop").await, json!({}));
    let ready = row(&device.key, "ready", "back");
    cameras_once(&proxy, |rows| rows == [ready.clone()]).await;
    withhold_and_offer_again(&proxy, &mut monitor, &device).await;

    let key = device.key.clone();
    drop(device);
    assert_eq!(monitor.heard().await, ToMonitor::Gone { key: key.clone() });
    cameras_once(&proxy, <[CameraRow]>::is_empty).await;
    let _: () = proxy
        .call("SetCameraOffered", &(&key, false))
        .await
        .unwrap();
    let rows: Vec<CameraRow> = proxy.call("Cameras", &()).await.unwrap();
    let state = "withheld".to_owned();
    let withheld: CameraRow = (key, state, String::new(), String::new(), Vec::new());
    assert_eq!(rows, [withheld]);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test(flavor = "current_thread")]
async fn a_camera_choice_names_a_paired_device() {
    let (_running, address) = start("off", None);
    let proxy = link_proxy(&address).await;
    let key = Identity::generate().public().to_string();
    for refused in [
        proxy
            .call::<_, _, ()>("SetCameraLens", &(&key, "front"))
            .await,
        proxy
            .call::<_, _, ()>("SetCameraOffered", &(&key, false))
            .await,
    ] {
        assert!(
            refused
                .unwrap_err()
                .to_string()
                .contains("isn't a paired device")
        );
    }
    for refused in [
        proxy.call::<_, _, ()>("SetCameraLens", &("", "")).await,
        proxy
            .call::<_, _, ()>("SetCameraOffered", &("nope", false))
            .await,
    ] {
        assert!(
            refused
                .unwrap_err()
                .to_string()
                .contains("not a device key")
        );
    }
    let rows: Vec<CameraRow> = proxy.call("Cameras", &()).await.unwrap();
    assert!(rows.is_empty());
}
