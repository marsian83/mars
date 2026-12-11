#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::time::SystemTime;

use futures_util::StreamExt;
use mars_link_proto::Identity;
use mars_link_proto::Joining;
use mars_link_proto::PairingCode;
use mars_link_proto::Session;
use mars_link_proto::frame_record;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time;

#[expect(
    dead_code,
    reason = "the shared rig has more helpers than this test needs"
)]
mod common;

use common::Running;
use common::WAIT;
use common::announce_and_be_dialled;
use common::identity_dialled_by;
use common::link_proxy;
use common::pair;
use common::read_record;
use common::wait_until_linked;

fn start(test: &str) -> (Running, String) {
    common::spawn(
        &format!("mars-link-test-{test}-{}", std::process::id()),
        |daemon, state| {
            daemon.arg("--state").arg(state);
        },
    )
}

#[tokio::test(flavor = "current_thread")]
async fn a_paired_device_is_dialled_after_its_beacon_and_pings_both_ways() {
    let (_running, address) = start("ping");
    let proxy = link_proxy(&address).await;
    let code: String = proxy.call("StartPairing", &()).await.unwrap();
    let laptop = code.parse::<PairingCode>().unwrap().laptop;
    let _: () = proxy.call("CancelPairing", &()).await.unwrap();
    let device = identity_dialled_by(&laptop);

    let (code, paired) = pair(&proxy, &device).await;
    assert_eq!(paired.peer, laptop);
    let devices: Vec<(String, String, String, String, bool)> =
        proxy.call("Devices", &()).await.unwrap();
    assert_eq!(devices[0].1, "Test tablet");
    assert_eq!(devices[0].2, "");

    let (mut stream, mut records, session) = announce_and_be_dialled(&device, &code, &paired).await;
    let Session {
        mut sealer,
        mut opener,
    } = session;

    let mut pinged = proxy.receive_signal("Pinged").await.unwrap();
    wait_until_linked(&proxy).await;

    let sent: bool = proxy
        .call("Ping", &(device.public().to_string(),))
        .await
        .unwrap();
    assert!(sent);
    let record = read_record(&mut stream, &mut records).await;
    let packet: serde_json::Value =
        serde_json::from_slice(&opener.open(&record).unwrap().unwrap()).unwrap();
    assert_eq!(packet["type"], "mars.ping");

    let ping = serde_json::json!({"id": 1, "type": "mars.ping", "body": {}});
    stream
        .write_all(&sealer.seal(&serde_json::to_vec(&ping).unwrap()))
        .await
        .unwrap();
    let signal = time::timeout(WAIT, pinged.next()).await.unwrap().unwrap();
    let from: String = signal.body().deserialize().unwrap();
    assert_eq!(from, device.public().to_string());
}

type ScreenRow = (
    u32,
    u32,
    u32,
    f64,
    f64,
    Vec<u32>,
    Vec<(i32, i32, i32, i32)>,
    Vec<(String, i32, i32, i32, i32, String)>,
);

#[tokio::test(flavor = "current_thread")]
async fn a_request_carries_the_model_and_screen_and_a_device_that_leaves_ends_it() {
    let (_running, address) = start("request");
    let proxy = link_proxy(&address).await;
    let code: String = proxy.call("StartPairing", &()).await.unwrap();
    let code: PairingCode = code.parse().unwrap();
    let closes_at: u64 = proxy.call("PairingClosesAt", &()).await.unwrap();
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!((now + 295..=now + 300).contains(&closes_at), "{closes_at}");

    let mut requests = proxy.receive_signal("PairingRequest").await.unwrap();
    let mut ended = proxy.receive_signal("PairingEnded").await.unwrap();
    let description = serde_json::json!({
        "model": "SM-F741B",
        "screen": {"width": 1080, "height": 2640, "rotation": 0, "density": 480,
                   "folds": [{"orientation": "HORIZONTAL", "left": 0, "top": 1320,
                              "right": 1080, "bottom": 1320, "state": "FLAT"}]},
    });
    let device = Identity::generate();
    let (_, hello) =
        Joining::start_described(&device, &code, "Flip", description.to_string().as_bytes());
    let mut stream = TcpStream::connect(code.addresses[0]).await.unwrap();
    stream.write_all(&frame_record(&hello)).await.unwrap();
    let request = time::timeout(WAIT, requests.next()).await.unwrap().unwrap();
    let (name, key, model, screen): (String, String, String, ScreenRow) =
        request.body().deserialize().unwrap();
    assert_eq!((name.as_str(), model.as_str()), ("Flip", "SM-F741B"));
    assert_eq!(key, device.public().to_string());
    assert_eq!((screen.0, screen.1), (360, 880));
    assert_eq!(screen.7[0].0, "horizontal");

    drop(stream);
    time::timeout(WAIT, ended.next()).await.unwrap().unwrap();
    let accepted: bool = proxy.call("AnswerPairing", &(true,)).await.unwrap();
    assert!(!accepted);
    let closes_at: u64 = proxy.call("PairingClosesAt", &()).await.unwrap();
    assert_eq!(closes_at, 0);
}
