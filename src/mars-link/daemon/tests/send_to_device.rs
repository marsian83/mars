#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::time::Duration;

use mars_link_proto::Identity;
use mars_link_proto::PairingCode;
use mars_link_proto::RecordReader;
use mars_link_proto::Session;
use tokio::net::TcpStream;
use tokio::time;
use zbus::Proxy;

mod common;

use common::Running;
use common::announce_and_be_dialled;
use common::identity_dialled_by;
use common::link_proxy;
use common::pair;
use common::read_record;
use common::send_packet;
use common::wait_until_linked;

fn start() -> (Running, String) {
    common::spawn(
        &format!("mars-link-send-to-device-test-{}", std::process::id()),
        |daemon, state| {
            daemon.arg("--state").arg(state);
        },
    )
}

struct Linked {
    key: String,
    stream: TcpStream,
    records: RecordReader,
    session: Session,
}

async fn linked_device(proxy: &Proxy<'_>) -> Linked {
    let code: String = proxy.call("StartPairing", &()).await.unwrap();
    let laptop = code.parse::<PairingCode>().unwrap().laptop;
    let _: () = proxy.call("CancelPairing", &()).await.unwrap();
    let device = identity_dialled_by(&laptop);
    let key = device.public().to_string();
    let (code, paired) = pair(proxy, &device).await;
    let (stream, records, session) = announce_and_be_dialled(&device, &code, &paired).await;
    wait_until_linked(proxy).await;
    Linked {
        key,
        stream,
        records,
        session,
    }
}

async fn next_of(linked: &mut Linked, kind: &str) -> serde_json::Value {
    loop {
        let record = read_record(&mut linked.stream, &mut linked.records).await;
        let packet: serde_json::Value =
            serde_json::from_slice(&linked.session.opener.open(&record).unwrap().unwrap()).unwrap();
        if packet["type"] == kind {
            return packet["body"].clone();
        }
    }
}

async fn refusal(proxy: &Proxy<'_>, method: &str, device: &str, value: &str) -> String {
    let answer: zbus::Result<bool> = proxy.call(method, &(device, value)).await;
    match answer {
        Err(zbus::Error::MethodError(_, Some(words), _)) => words,
        other => panic!("{method}({value:?}) was not refused with words: {other:?}"),
    }
}

async fn tell_capabilities(linked: &mut Linked, incoming: &[&str]) -> serde_json::Value {
    send_packet(
        &mut linked.stream,
        &mut linked.session.sealer,
        "mars.capabilities",
        serde_json::json!({ "incomingCapabilities": incoming }),
    )
    .await;
    next_of(linked, "mars.capabilities").await
}

#[tokio::test(flavor = "current_thread")]
async fn text_and_links_reach_the_device_and_bad_ones_are_refused() {
    let (_running, address) = start();
    let proxy = link_proxy(&address).await;
    let mut linked = linked_device(&proxy).await;

    let answer = tell_capabilities(&mut linked, &[]).await;
    let sent = answer["outgoingCapabilities"].as_array().unwrap();
    assert!(sent.contains(&serde_json::json!("mars.url.open")));
    assert!(sent.contains(&serde_json::json!("mars.clipboard")));
    assert!(sent.contains(&serde_json::json!("mars.text")));
    assert!(sent.contains(&serde_json::json!("mars.clipboard.connect")));

    let key = linked.key.clone();
    let words = refusal(&proxy, "OpenUrl", &key, "https://example.com").await;
    assert!(words.contains("can't open links"), "{words}");
    let words = refusal(&proxy, "SendText", &key, "a note").await;
    assert!(words.contains("can't take text"), "{words}");
    tell_capabilities(&mut linked, &["mars.url.open", "mars.text"]).await;

    let done: bool = proxy
        .call("SendText", &(key.as_str(), "a note from the laptop"))
        .await
        .unwrap();
    assert!(done);
    let body = next_of(&mut linked, "mars.text").await;
    assert_eq!(body, serde_json::json!({"text": "a note from the laptop"}));

    let url = "https://example.com/path?q=1#top";
    let done: bool = proxy.call("OpenUrl", &(key.as_str(), url)).await.unwrap();
    assert!(done);
    let body = next_of(&mut linked, "mars.url.open").await;
    assert_eq!(body, serde_json::json!({"url": url}));

    for url in ["file:///etc/passwd", "intent://x#Intent;end", "https://"] {
        refusal(&proxy, "OpenUrl", &key, url).await;
    }
    let long = format!("https://example.com/{}", "a".repeat(9000));
    refusal(&proxy, "OpenUrl", &key, &long).await;
    refusal(&proxy, "SendText", &key, "").await;
    let huge = "a".repeat((1 << 20) + 1);
    refusal(&proxy, "SendText", &key, &huge).await;

    let stranger = Identity::generate().public().to_string();
    let words = refusal(&proxy, "OpenUrl", &stranger, "https://example.com").await;
    assert!(words.contains("isn't linked"), "{words}");

    drop(linked);
    for _ in 0..100 {
        let answer: zbus::Result<bool> = proxy.call("SendText", &(key.as_str(), "late")).await;
        if let Err(zbus::Error::MethodError(_, Some(words), _)) = answer {
            assert!(words.contains("isn't linked"), "{words}");
            return;
        }
        time::sleep(Duration::from_millis(50)).await;
    }
    panic!("SendText still went through after the device left");
}
