#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]
#![expect(
    clippy::unused_self,
    reason = "the interface macro needs the receiver on constant properties"
)]

use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use mars_link_proto::Opener;
use mars_link_proto::PairingCode;
use mars_link_proto::RecordReader;
use mars_link_proto::Sealer;
use std::collections::HashMap;
use std::path::Path;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time;
use zbus::Connection;
use zbus::interface;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;
use zbus::zvariant::Value;

#[expect(
    dead_code,
    reason = "the shared rig has more helpers than this test needs"
)]
mod common;

use common::Running;
use common::announce_and_be_dialled;
use common::identity_dialled_by;
use common::link_proxy;
use common::pair;
use common::read_record;
use common::wait_until_linked;

fn start() -> (Running, String) {
    common::spawn(
        &format!("mars-link-media-test-{}", std::process::id()),
        |daemon, state| {
            daemon.arg("--state").arg(state);
        },
    )
}

const PLAYER_NAME: &str = "org.mpris.MediaPlayer2.fake";
const PLAYER_PATH: &str = "/org/mpris/MediaPlayer2";
const IDENTITY: &str = "Fake Player";
const ART: &[u8] = b"\x89PNG\r\n\x1a\ncover";
const ART_BASE64: &str = "iVBORw0KGgpjb3Zlcg==";

type Calls = Arc<Mutex<Vec<String>>>;

struct Root;

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    #[zbus(property)]
    fn identity(&self) -> String {
        IDENTITY.to_owned()
    }
}

struct FakePlayer {
    calls: Calls,
    title: String,
    volume: f64,
    art_url: String,
}

impl FakePlayer {
    fn note(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_owned());
    }
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl FakePlayer {
    fn play_pause(&self) {
        self.note("PlayPause");
    }

    fn next(&self) {
        self.note("Next");
    }

    fn seek(&self, micros: i64) {
        self.note(&format!("Seek {micros}"));
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        "Playing".to_owned()
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let mut metadata = HashMap::new();
        metadata.insert(
            "xesam:title".to_owned(),
            Value::from(self.title.as_str()).try_into().unwrap(),
        );
        metadata.insert(
            "xesam:artist".to_owned(),
            Value::from(vec!["First", "Second"]).try_into().unwrap(),
        );
        metadata.insert(
            "mpris:artUrl".to_owned(),
            Value::from(self.art_url.as_str()).try_into().unwrap(),
        );
        metadata.insert(
            "mpris:length".to_owned(),
            Value::from(200_000_000_i64).try_into().unwrap(),
        );
        metadata
    }

    #[zbus(property)]
    fn position(&self) -> i64 {
        5_000_000
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.volume
    }

    #[zbus(property)]
    fn set_volume(&mut self, volume: f64) {
        self.volume = volume;
        self.note(&format!("Volume {volume:.2}"));
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }
}

async fn start_fake_player(address: &str, calls: &Calls, art_url: String) -> Connection {
    zbus::connection::Builder::address(address)
        .unwrap()
        .serve_at(PLAYER_PATH, Root)
        .unwrap()
        .serve_at(
            PLAYER_PATH,
            FakePlayer {
                calls: Arc::clone(calls),
                title: "First song".to_owned(),
                volume: 0.5,
                art_url,
            },
        )
        .unwrap()
        .name(PLAYER_NAME)
        .unwrap()
        .build()
        .await
        .unwrap()
}

struct Device {
    stream: TcpStream,
    records: RecordReader,
    sealer: Sealer,
    opener: Opener,
}

impl Device {
    async fn send(&mut self, kind: &str, body: serde_json::Value) {
        let packet = serde_json::json!({"id": 1, "type": kind, "body": body});
        self.stream
            .write_all(&self.sealer.seal(&serde_json::to_vec(&packet).unwrap()))
            .await
            .unwrap();
    }

    async fn receive(&mut self, kind: &str) -> serde_json::Value {
        loop {
            let record = read_record(&mut self.stream, &mut self.records).await;
            let packet: serde_json::Value =
                serde_json::from_slice(&self.opener.open(&record).unwrap().unwrap()).unwrap();
            if packet["type"] == kind {
                return packet["body"].clone();
            }
        }
    }

    async fn status(&mut self) -> serde_json::Value {
        loop {
            let body = self.receive("mars.mpris").await;
            if body.get("player").is_some() {
                return body;
            }
        }
    }

    async fn player_list(&mut self) -> Vec<String> {
        for _ in 0..100 {
            self.send(
                "mars.mpris.request",
                serde_json::json!({"requestPlayerList": true}),
            )
            .await;
            let body = self.receive("mars.mpris").await;
            let list: Vec<String> = serde_json::from_value(body["playerList"].clone()).unwrap();
            if !list.is_empty() {
                return list;
            }
            time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the fake player never showed in the list");
    }
}

async fn expect_call(calls: &Calls, call: &str) {
    for _ in 0..100 {
        if calls.lock().unwrap().iter().any(|seen| seen == call) {
            return;
        }
        time::sleep(Duration::from_millis(50)).await;
    }
    panic!(
        "the fake player never got {call}: {:?}",
        calls.lock().unwrap()
    );
}

async fn check_status(device: &mut Device, art_url: &str) {
    device
        .send(
            "mars.mpris.request",
            serde_json::json!({"player": IDENTITY, "requestNowPlaying": true, "requestVolume": true}),
        )
        .await;
    let status = device.status().await;
    assert_eq!(status["player"], IDENTITY);
    assert_eq!(status["title"], "First song");
    assert_eq!(status["artist"], "First, Second");
    assert_eq!(status["isPlaying"], true);
    assert_eq!(status["length"], 200_000);
    assert_eq!(status["pos"], 5000);
    assert_eq!(status["volume"], 50);
    assert_eq!(status["canSeek"], true);
    let shown = status["albumArtUrl"].as_str().unwrap().to_owned();
    assert!(shown.starts_with(&format!("{art_url}#")));

    device
        .send(
            "mars.mpris.request",
            serde_json::json!({"player": IDENTITY, "albumArtUrl": shown}),
        )
        .await;
    let art = loop {
        let body = device.status().await;
        if body["transferringAlbumArt"] == true {
            break body;
        }
    };
    assert_eq!(art["albumArtUrl"], shown);
    assert_eq!(art["albumArt"], ART_BASE64);
}

async fn send_controls(device: &mut Device, calls: &Calls) {
    device
        .send(
            "mars.mpris.request",
            serde_json::json!({"player": IDENTITY, "action": "PlayPause"}),
        )
        .await;
    expect_call(calls, "PlayPause").await;
    device
        .send(
            "mars.mpris.request",
            serde_json::json!({"player": IDENTITY, "Seek": 10_000_000}),
        )
        .await;
    expect_call(calls, "Seek 10000000").await;
    device
        .send(
            "mars.mpris.request",
            serde_json::json!({"player": IDENTITY, "setVolume": 30}),
        )
        .await;
    expect_call(calls, "Volume 0.30").await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_linked_device_lists_reads_controls_and_follows_a_player() {
    let (_running, address) = start();
    let proxy = link_proxy(&address).await;
    let code: String = proxy.call("StartPairing", &()).await.unwrap();
    let laptop = code.parse::<PairingCode>().unwrap().laptop;
    let _: () = proxy.call("CancelPairing", &()).await.unwrap();
    let device = identity_dialled_by(&laptop);
    let (code, paired) = pair(&proxy, &device).await;
    let (stream, records, session) = announce_and_be_dialled(&device, &code, &paired).await;
    wait_until_linked(&proxy).await;
    let mut device = Device {
        stream,
        records,
        sealer: session.sealer,
        opener: session.opener,
    };

    let art = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("mars-link-media-art-{}.png", std::process::id()));
    std::fs::write(&art, ART).unwrap();
    let art_url = format!("file://{}", art.display());
    let calls = Calls::default();
    let player_bus = start_fake_player(&address, &calls, art_url.clone()).await;

    assert_eq!(device.player_list().await, [IDENTITY]);

    check_status(&mut device, &art_url).await;
    std::fs::remove_file(&art).ok();

    send_controls(&mut device, &calls).await;

    loop {
        let update = device.status().await;
        if update["title"] == "First song" && update["volume"] == 30 {
            break;
        }
    }

    let reference = player_bus
        .object_server()
        .interface::<_, FakePlayer>(PLAYER_PATH)
        .await
        .unwrap();
    reference.get_mut().await.title = "Second song".to_owned();
    let emitter: SignalEmitter<'_> = reference.signal_emitter().clone();
    reference
        .get()
        .await
        .metadata_changed(&emitter)
        .await
        .unwrap();
    loop {
        let update = device.status().await;
        if update["title"] == "Second song" {
            assert_eq!(update["player"], IDENTITY);
            break;
        }
    }

    drop(emitter);
    drop(reference);
    drop(player_bus);
    let gone = device.receive("mars.mpris").await;
    assert_eq!(gone["playerList"], serde_json::json!([]));
}
