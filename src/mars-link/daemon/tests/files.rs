#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::path::Path;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use std::time::Instant;

use futures_util::StreamExt;
use mars_link_proto::Opener;
use mars_link_proto::PairingCode;
use mars_link_proto::RecordReader;
use mars_link_proto::Sealer;
use mars_link_proto::Session;
use serde_json::Value;
use serde_json::json;
use sha2::Digest;
use sha2::Sha256;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time;
use zbus::Proxy;
use zbus::proxy::SignalStream;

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
use common::wait_until_linked;

fn start(test: &str) -> (Running, String, PathBuf) {
    let mut downloads = PathBuf::new();
    let (running, address) = common::spawn(
        &format!("mars-link-files-{test}-{}", std::process::id()),
        |daemon, state| {
            std::fs::remove_dir_all(state).ok();
            std::fs::create_dir_all(state).unwrap();
            downloads = state.join("Downloads");
            daemon
                .arg("--state")
                .arg(state)
                .env("XDG_DOWNLOAD_DIR", &downloads)
                .env("MARS_PREFIX", state.join("prefix"));
        },
    );
    (running, address, downloads.join("mars-link"))
}

type TransferRow = (
    u64,
    String,
    bool,
    String,
    u64,
    u64,
    String,
    String,
    Vec<(String, u64)>,
);

const CHUNK_TAG: u8 = 0;
const CHUNK_HEADER_LEN: usize = 21;
const SENT_FILE_BYTES: usize = 24 * 1024 * 1024;
const ACK_EVERY_BYTES: u64 = 1024 * 1024;
const APP_BYTES: usize = 2 * 1024 * 1024;
const APP_VERSION: u64 = 466_448;
const QUIET_FOR: Duration = Duration::from_secs(1);

struct Device {
    stream: TcpStream,
    records: RecordReader,
    sealer: Sealer,
    opener: Opener,
}

enum Heard {
    Packet(String, Value),
    Chunk {
        transfer: u64,
        file: u32,
        offset: u64,
        data: Vec<u8>,
    },
}

impl Device {
    async fn link(proxy: &Proxy<'_>) -> (Self, String) {
        let code: String = proxy.call("StartPairing", &()).await.unwrap();
        let laptop = code.parse::<PairingCode>().unwrap().laptop;
        let _: () = proxy.call("CancelPairing", &()).await.unwrap();
        let identity = identity_dialled_by(&laptop);
        let key = identity.public().to_string();
        let (code, paired) = pair(proxy, &identity).await;
        let (stream, records, session) = announce_and_be_dialled(&identity, &code, &paired).await;
        let Session { sealer, opener } = session;
        wait_until_linked(proxy).await;
        let device = Self {
            stream,
            records,
            sealer,
            opener,
        };
        (device, key)
    }

    async fn send(&mut self, message: &[u8]) {
        self.stream
            .write_all(&self.sealer.seal(message))
            .await
            .unwrap();
    }

    async fn packet(&mut self, kind: &str, body: Value) {
        let packet = json!({"id": 1, "type": kind, "body": body});
        self.send(&serde_json::to_vec(&packet).unwrap()).await;
    }

    async fn chunk(&mut self, transfer: u64, file: u32, offset: u64, data: &[u8]) {
        let mut message = vec![CHUNK_TAG];
        message.extend_from_slice(&transfer.to_be_bytes());
        message.extend_from_slice(&file.to_be_bytes());
        message.extend_from_slice(&offset.to_be_bytes());
        message.extend_from_slice(data);
        self.send(&message).await;
    }

    async fn hear(&mut self) -> Heard {
        let mut buffer = vec![0; 256 * 1024];
        loop {
            while let Some(record) = self.records.next_record() {
                let Some(message) = self.opener.open(&record).unwrap() else {
                    continue;
                };
                if message[0] == CHUNK_TAG {
                    let header = &message[1..CHUNK_HEADER_LEN];
                    return Heard::Chunk {
                        transfer: u64::from_be_bytes(header[..8].try_into().unwrap()),
                        file: u32::from_be_bytes(header[8..12].try_into().unwrap()),
                        offset: u64::from_be_bytes(header[12..20].try_into().unwrap()),
                        data: message[CHUNK_HEADER_LEN..].to_vec(),
                    };
                }
                let packet: Value = serde_json::from_slice(&message).unwrap();
                let kind = packet["type"].as_str().unwrap().to_owned();
                return Heard::Packet(kind, packet["body"].clone());
            }
            let read = time::timeout(WAIT, self.stream.read(&mut buffer))
                .await
                .unwrap()
                .unwrap();
            assert!(read > 0, "the laptop closed the link");
            self.records.push(&buffer[..read]);
        }
    }

    async fn hear_packet(&mut self, wanted: &str) -> Value {
        loop {
            if let Heard::Packet(kind, body) = self.hear().await
                && kind == wanted
            {
                return body;
            }
        }
    }
}

async fn ended(changes: &mut SignalStream<'_>, transfer: u64) -> TransferRow {
    loop {
        let message = time::timeout(WAIT, changes.next()).await.unwrap().unwrap();
        let (row,): (TransferRow,) = message.body().deserialize().unwrap();
        if row.0 == transfer && row.3 != "sending" && row.3 != "receiving" {
            return row;
        }
    }
}

fn generated(size: usize) -> Vec<u8> {
    let mut state: u32 = 0x9e37_79b9;
    (0..size)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

async fn send_two_files(
    device: &mut Device,
    changes: &mut SignalStream<'_>,
    transfer: u64,
    pdf: &[u8],
) {
    let files = json!([
        {"name": "boarding-pass.pdf", "size": pdf.len(), "mime": "application/pdf"},
        {"name": "../escape.txt", "size": 0, "mime": "text/plain"},
    ]);
    device
        .packet(
            "mars.file.offer",
            json!({"transfer": transfer, "files": files}),
        )
        .await;
    let answer = device.hear_packet("mars.file.answer").await;
    assert_eq!(answer, json!({"transfer": transfer, "accepted": true}));
    device.chunk(transfer, 0, 0, &pdf[..60_000]).await;
    device.chunk(transfer, 0, 60_000, &pdf[60_000..]).await;
    device.chunk(transfer, 1, 0, &[]).await;
    while device.hear_packet("mars.file.ack").await["file"] != 2 {}
    let row = ended(changes, transfer).await;
    assert_eq!(row.3, "done");
    assert!(!row.2);
    assert_eq!(row.7, "2 files");
    let sizes: Vec<u64> = row.8.iter().map(|(_, size)| *size).collect();
    assert_eq!(sizes, [pdf.len() as u64, 0]);
    assert!(row.8.iter().all(|(path, _)| Path::new(path).is_file()));
}

async fn refused_for_space(device: &mut Device) {
    let huge = json!([{"name": "huge.iso", "size": 1u64 << 60, "mime": ""}]);
    device
        .packet("mars.file.offer", json!({"transfer": 13, "files": huge}))
        .await;
    let answer = device.hear_packet("mars.file.answer").await;
    assert_eq!(answer["accepted"], false);
    assert_eq!(answer["refused"], "space");
    assert!(answer["free"].as_u64().unwrap() > 0);
}

async fn canceled_halfway(device: &mut Device, changes: &mut SignalStream<'_>, folder: &Path) {
    let partial = json!([{"name": "half.bin", "size": 200_000, "mime": ""}]);
    device
        .packet("mars.file.offer", json!({"transfer": 14, "files": partial}))
        .await;
    device.hear_packet("mars.file.answer").await;
    device.chunk(14, 0, 0, &vec![7; 50_000]).await;
    device
        .packet(
            "mars.file.cancel",
            json!({"transfer": 14, "reason": "canceled"}),
        )
        .await;
    assert_eq!(ended(changes, 14).await.3, "canceled");
    let left: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| {
            name.contains("half") || Path::new(name).extension().is_some_and(|it| it == "part")
        })
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[tokio::test(flavor = "current_thread")]
async fn files_from_the_device_land_in_downloads_and_never_overwrite() {
    let (_running, address, folder) = start("receive");
    let proxy = link_proxy(&address).await;
    let (mut device, _) = Device::link(&proxy).await;
    let mut changes = proxy.receive_signal("TransferChanged").await.unwrap();
    let pdf = generated(100_000);

    send_two_files(&mut device, &mut changes, 11, &pdf).await;
    send_two_files(&mut device, &mut changes, 12, &pdf).await;
    assert_eq!(
        std::fs::read(folder.join("boarding-pass.pdf")).unwrap(),
        pdf
    );
    assert_eq!(
        std::fs::read(folder.join("boarding-pass (2).pdf")).unwrap(),
        pdf
    );
    assert!(folder.join(".._escape.txt").exists());
    assert!(folder.join(".._escape (2).txt").exists());

    refused_for_space(&mut device).await;
    canceled_halfway(&mut device, &mut changes, &folder).await;
}

async fn receive_whole(device: &mut Device, transfer: u64, size: usize) -> Vec<u8> {
    let mut received = Vec::with_capacity(size);
    let mut acked = 0;
    while received.len() < size {
        let Heard::Chunk {
            transfer: which,
            file,
            offset,
            data,
        } = device.hear().await
        else {
            continue;
        };
        assert_eq!((which, file, offset), (transfer, 0, received.len() as u64));
        received.extend_from_slice(&data);
        let at = received.len() as u64;
        if at - acked >= ACK_EVERY_BYTES && at < size as u64 {
            acked = at;
            device
                .packet(
                    "mars.file.ack",
                    json!({"transfer": transfer, "file": 0, "offset": at}),
                )
                .await;
        }
    }
    device
        .packet(
            "mars.file.ack",
            json!({"transfer": transfer, "file": 1, "offset": 0}),
        )
        .await;
    received
}

async fn accept_offer(device: &mut Device, transfer: u64) -> Value {
    let offer = device.hear_packet("mars.file.offer").await;
    assert_eq!(offer["transfer"], transfer);
    accepted(device, &offer).await;
    offer
}

async fn accepted(device: &mut Device, offer: &Value) {
    let answer = json!({"transfer": offer["transfer"], "accepted": true});
    device.packet("mars.file.answer", answer).await;
}

#[tokio::test(flavor = "current_thread")]
async fn send_files_reaches_the_device_whole_and_can_be_canceled() {
    let (running, address, _) = start("send");
    let proxy = link_proxy(&address).await;
    let (mut device, key) = Device::link(&proxy).await;
    let mut changes = proxy.receive_signal("TransferChanged").await.unwrap();
    let contents = generated(SENT_FILE_BYTES);
    let path = running.state.join("big.bin");
    std::fs::write(&path, &contents).unwrap();
    let paths = vec![path.display().to_string()];
    let relative = vec!["relative.bin".to_owned()];
    let refused = proxy
        .call::<_, _, u64>("SendFiles", &(key.as_str(), relative))
        .await;
    assert!(refused.is_err());

    let started = Instant::now();
    let transfer: u64 = proxy
        .call("SendFiles", &(key.as_str(), paths.clone()))
        .await
        .unwrap();
    let offer = accept_offer(&mut device, transfer).await;
    assert_eq!(offer["files"][0]["name"], "big.bin");
    assert_eq!(offer["files"][0]["size"], SENT_FILE_BYTES);
    let received = receive_whole(&mut device, transfer, SENT_FILE_BYTES).await;
    let row = ended(&mut changes, transfer).await;
    let took = started.elapsed();
    assert_eq!(received.len(), contents.len());
    assert!(received.iter().eq(contents.iter()));
    assert_eq!(row.3, "done");
    assert_eq!(row.6, "Sent big.bin to Test tablet");
    let rate = SENT_FILE_BYTES as f64 / took.as_secs_f64() / 1e6;
    eprintln!("the daemon sent {SENT_FILE_BYTES} bytes in {took:.2?}: {rate:.0} MB/s");

    let transfer: u64 = proxy
        .call("SendFiles", &(key.as_str(), paths))
        .await
        .unwrap();
    accept_offer(&mut device, transfer).await;
    let canceled: bool = proxy.call("CancelTransfer", &(transfer,)).await.unwrap();
    assert!(canceled);
    let cancel = device.hear_packet("mars.file.cancel").await;
    assert_eq!(cancel, json!({"transfer": transfer, "reason": "canceled"}));
    assert_eq!(ended(&mut changes, transfer).await.3, "canceled");
}

#[tokio::test(flavor = "current_thread")]
async fn the_send_command_ends_when_the_daemon_dies_during_a_transfer() {
    let (mut running, address, _) = start("send-command");
    let proxy = link_proxy(&address).await;
    let (mut device, _) = Device::link(&proxy).await;
    let path = running.state.join("big.bin");
    std::fs::write(&path, generated(SENT_FILE_BYTES)).unwrap();
    let sending = tokio::process::Command::new(env!("CARGO_BIN_EXE_mars-link"))
        .arg("send")
        .arg(&path)
        .env("DBUS_SESSION_BUS_ADDRESS", &address)
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let offer = device.hear_packet("mars.file.offer").await;
    accepted(&mut device, &offer).await;
    while !matches!(device.hear().await, Heard::Chunk { .. }) {}
    running.daemon.kill().unwrap();
    let ended = time::timeout(WAIT, sending.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    let told = String::from_utf8_lossy(&ended.stderr);
    assert_eq!(ended.status.code(), Some(1), "{told}");
    assert!(told.contains("mars-link stopped"), "{told}");
}

async fn tell_version(device: &mut Device, version: u64) {
    let body =
        json!({"incomingCapabilities": [], "outgoingCapabilities": [], "appVersion": version});
    device.packet("mars.capabilities", body).await;
    device.hear_packet("mars.capabilities").await;
}

async fn hears_no_offer(device: &mut Device) {
    let quiet_until = time::Instant::now() + QUIET_FOR;
    while let Ok(heard) = time::timeout_at(quiet_until, device.hear()).await {
        if let Heard::Packet(kind, _) = heard {
            assert_ne!(kind, "mars.file.offer");
        }
    }
}

fn place_app(running: &Running) -> (Vec<u8>, String) {
    let folder = running.state.join("prefix/share/mars/link");
    std::fs::create_dir_all(&folder).unwrap();
    let app = generated(APP_BYTES);
    let sha256: String = Sha256::digest(&app)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .concat();
    std::fs::write(folder.join("mars-link.apk"), &app).unwrap();
    let version = format!("versionCode={APP_VERSION}\nversionName=0.1.0\nsha256={sha256}\n");
    std::fs::write(folder.join("mars-link.apk.version"), version).unwrap();
    (app, sha256)
}

#[tokio::test(flavor = "current_thread")]
async fn an_older_app_gets_the_laptops_build_once() {
    let (running, address, _) = start("update");
    let proxy = link_proxy(&address).await;
    let (mut device, _) = Device::link(&proxy).await;

    tell_version(&mut device, 1).await;
    hears_no_offer(&mut device).await;

    let (app, sha256) = place_app(&running);
    tell_version(&mut device, APP_VERSION).await;
    hears_no_offer(&mut device).await;
    tell_version(&mut device, APP_VERSION + 1).await;
    hears_no_offer(&mut device).await;

    tell_version(&mut device, 1).await;
    let offer = device.hear_packet("mars.file.offer").await;
    assert_eq!(
        offer["app"],
        json!({"versionCode": APP_VERSION, "sha256": sha256})
    );
    assert_eq!(offer["files"][0]["name"], "mars-link.apk");
    assert_eq!(offer["files"][0]["size"], APP_BYTES);
    let transfer = offer["transfer"].as_u64().unwrap();
    device
        .packet(
            "mars.file.answer",
            json!({"transfer": transfer, "accepted": true}),
        )
        .await;
    let received = receive_whole(&mut device, transfer, APP_BYTES).await;
    assert_eq!(received, app);

    tell_version(&mut device, 1).await;
    hears_no_offer(&mut device).await;
    let rows: Vec<TransferRow> = proxy.call("Transfers", &()).await.unwrap();
    assert!(rows.is_empty());
}
