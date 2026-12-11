#![expect(clippy::unwrap_used, reason = "tests stop at the first surprise")]

use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::io::Read;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::task::Context;
use std::task::Poll;
use std::time::Duration;
use std::time::Instant;

use blake2::Blake2s256;
use blake2::Digest;
use mars_link_core::Carrier;
use mars_link_core::Node;
use mars_link_core::NodeConfig;
use mars_link_core::NodeHandle;
use mars_link_core::Notice;
use mars_link_core::Notices;
use mars_link_core::Via;
use mars_link_files::AppUpdate;
use mars_link_files::FileInfo;
use mars_link_files::Outcome;
use mars_link_files::Purpose;
use mars_link_files::ReadyFiles;
use mars_link_files::Refusal;
use mars_link_files::Sinks;
use mars_link_files::TransferEvent;
use mars_link_files::TransferId;
use mars_link_files::Transfers;
use mars_link_proto::PairingCode;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;
use tokio::io::DuplexStream;
use tokio::io::ReadBuf;
use tokio::io::ReadHalf;
use tokio::io::WriteHalf;
use tokio::sync::mpsc;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::task::JoinHandle;
use tokio::time;

const WAIT: Duration = Duration::from_secs(10);
const TRANSFER_WAIT: Duration = Duration::from_mins(2);
const CABLE_BUFFER: usize = 256 * 1024;
const MIB: u64 = 1024 * 1024;
const BIG_FILE_BYTES: u64 = 300 * MIB;
const CABLE_PIECE: usize = 64 * 1024;
const CABLE_PIECE_GAP: Duration = Duration::from_millis(1);
const SLOW_SMALL_MESSAGE: Duration = Duration::from_millis(250);
const CHUNK_TAG: u8 = 0;
const PASSED_BEFORE_HOLDING_BYTES: u64 = 8 * MIB;
const ENDLESS_FILE_BYTES: u64 = 64 * 1024 * MIB;
const LANE_CHECK_PASSED: Duration = Duration::from_millis(300);
const NOWHERE: &str = "/dev/null";

enum Gate {
    HoldAfter(u64),
    Release,
}

struct Side {
    handle: NodeHandle,
    transfers: Transfers,
    events: UnboundedReceiver<TransferEvent>,
    messages: UnboundedReceiver<(Vec<u8>, Instant)>,
    gate: mpsc::UnboundedSender<Gate>,
    folder: PathBuf,
}

impl Side {
    fn hold_chunks_after(&self, bytes: u64) {
        self.gate.send(Gate::HoldAfter(bytes)).unwrap();
    }

    fn release_chunks(&self) {
        self.gate.send(Gate::Release).unwrap();
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.folder).ok();
    }
}

fn start(test: &str, name: &str) -> Side {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mars-link-files-{test}-{name}-{}",
        std::process::id()
    ));
    std::fs::remove_dir_all(&folder).ok();
    std::fs::create_dir_all(&folder).unwrap();
    let config = NodeConfig {
        state_dir: folder.join("state"),
        name: name.to_owned(),
        direct_group: None,
    };
    let (node, handle, notices) = Node::start(config).unwrap();
    tokio::spawn(node.run());
    let (transfers, events) = Transfers::new(handle.clone());
    let (heard, messages) = mpsc::unbounded_channel();
    let (gate, gated) = mpsc::unbounded_channel();
    tokio::spawn(pump(notices, transfers.clone(), heard, gated));
    Side {
        handle,
        transfers,
        events,
        messages,
        gate,
        folder,
    }
}

async fn pump(
    mut notices: Notices,
    transfers: Transfers,
    heard: mpsc::UnboundedSender<(Vec<u8>, Instant)>,
    mut gate: UnboundedReceiver<Gate>,
) {
    let deliver = |peer, message: Vec<u8>| {
        if !transfers.on_message(peer, &message) {
            heard.send((message, Instant::now())).ok();
        }
    };
    let mut allowed = u64::MAX;
    let mut held = VecDeque::new();
    loop {
        tokio::select! {
            biased;
            Some(change) = gate.recv() => {
                allowed = match change {
                    Gate::HoldAfter(bytes) => bytes,
                    Gate::Release => u64::MAX,
                };
            }
            notice = notices.recv() => match notice {
                Some(Notice::Message { peer, message })
                    if message.first() == Some(&CHUNK_TAG) =>
                {
                    held.push_back((peer, message));
                }
                Some(Notice::Message { peer, message }) => deliver(peer, message),
                Some(_) => {}
                None => return,
            },
        }
        while let Some((_, message)) = held.front()
            && message.len() as u64 <= allowed
        {
            allowed -= message.len() as u64;
            let (peer, message) = held.pop_front().unwrap();
            deliver(peer, message);
        }
    }
}

async fn paired(test: &str) -> (Side, Side) {
    let laptop = start(test, "laptop");
    let device = start(test, "device");
    let code: PairingCode = laptop
        .handle
        .start_pairing()
        .await
        .unwrap()
        .unwrap()
        .parse()
        .unwrap();
    let joining = tokio::spawn({
        let device = device.handle.clone();
        async move { device.join(code).await }
    });
    let laptop_handle = laptop.handle.clone();
    for _ in 0..200 {
        if laptop_handle.answer_pairing(true).await.unwrap() {
            break;
        }
        time::sleep(Duration::from_millis(25)).await;
    }
    joining.await.unwrap().unwrap().unwrap();
    wait_until_via(&laptop, Via::Network).await;
    wait_until_via(&device, Via::Network).await;
    (laptop, device)
}

async fn wait_until_via(side: &Side, via: Via) {
    for _ in 0..400 {
        let devices = side.handle.devices().await.unwrap();
        if !devices.is_empty() && devices.iter().all(|device| device.via() == Some(via)) {
            return;
        }
        time::sleep(Duration::from_millis(25)).await;
    }
    panic!("never linked over {via:?}");
}

fn cable() -> (DuplexStream, DuplexStream, JoinHandle<()>) {
    let (laptop_end, laptop_middle) = tokio::io::duplex(CABLE_BUFFER);
    let (device_end, device_middle) = tokio::io::duplex(CABLE_BUFFER);
    let wire = tokio::spawn(async move {
        let (laptop_in, laptop_out) = tokio::io::split(laptop_middle);
        let (device_in, device_out) = tokio::io::split(device_middle);
        tokio::join!(
            slow_copy(laptop_in, device_out),
            slow_copy(device_in, laptop_out)
        );
    });
    (laptop_end, device_end, wire)
}

async fn slow_copy(mut from: ReadHalf<DuplexStream>, mut to: WriteHalf<DuplexStream>) {
    let mut buffer = vec![0; CABLE_PIECE];
    while let Ok(length @ 1..) = from.read(&mut buffer).await {
        if to.write_all(&buffer[..length]).await.is_err() {
            return;
        }
        time::sleep(CABLE_PIECE_GAP).await;
    }
}

struct Counted {
    inner: DuplexStream,
    written: Arc<AtomicU64>,
}

impl AsyncRead for Counted {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(context, buffer)
    }
}

impl AsyncWrite for Counted {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.inner).poll_write(context, bytes);
        if let Poll::Ready(Ok(length)) = written {
            self.written.fetch_add(length as u64, Ordering::Relaxed);
        }
        written
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(context)
    }
}

async fn plug_cable(laptop: &Side, device: &Side, written: Arc<AtomicU64>) -> JoinHandle<()> {
    let (laptop_end, device_end, wire) = cable();
    let device_end = Counted {
        inner: device_end,
        written,
    };
    let accepting = tokio::spawn({
        let laptop = laptop.handle.clone();
        async move { laptop.accept_cable(Box::new(laptop_end) as Carrier).await }
    });
    time::timeout(
        WAIT,
        device
            .handle
            .open_cable(Box::new(device_end), laptop.handle.public_key()),
    )
    .await
    .unwrap()
    .unwrap()
    .unwrap();
    accepting.await.unwrap().unwrap().unwrap();
    wait_until_via(laptop, Via::Cable).await;
    wait_until_via(device, Via::Cable).await;
    wire
}

fn write_generated(path: &Path, size: u64, seed: u64) -> [u8; 32] {
    let mut file = File::create(path).unwrap();
    let mut hasher = Blake2s256::new();
    let mut state = seed | 1;
    let mut block = vec![0u8; usize::try_from(MIB).unwrap()];
    let mut left = size;
    while left > 0 {
        for word in block.chunks_exact_mut(8) {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            word.copy_from_slice(&state.to_le_bytes());
        }
        let take = usize::try_from(left.min(MIB)).unwrap();
        file.write_all(&block[..take]).unwrap();
        hasher.update(&block[..take]);
        left -= take as u64;
    }
    hasher.finalize().into()
}

fn hash_of(path: &Path) -> [u8; 32] {
    let mut file = File::open(path).unwrap();
    let mut hasher = Blake2s256::new();
    let mut block = vec![0u8; usize::try_from(MIB).unwrap()];
    loop {
        let read = file.read(&mut block).unwrap();
        if read == 0 {
            return hasher.finalize().into();
        }
        hasher.update(&block[..read]);
    }
}

struct Outgoing {
    files: Vec<FileInfo>,
    opened: Vec<File>,
    hashes: Vec<[u8; 32]>,
}

fn outgoing(side: &Side, sizes: &[u64]) -> Outgoing {
    let mut files = Vec::new();
    let mut opened = Vec::new();
    let mut hashes = Vec::new();
    for (index, &size) in sizes.iter().enumerate() {
        let name = format!("generated {index}.bin");
        let path = side.folder.join(&name);
        hashes.push(write_generated(&path, size, index as u64 + 7));
        opened.push(File::open(&path).unwrap());
        files.push(FileInfo {
            name,
            size,
            mime: "application/octet-stream".to_owned(),
        });
    }
    Outgoing {
        files,
        opened,
        hashes,
    }
}

fn endless(side: &Side) -> Outgoing {
    let name = "endless.bin".to_owned();
    let path = side.folder.join(&name);
    let file = File::create(&path).unwrap();
    file.set_len(ENDLESS_FILE_BYTES).unwrap();
    Outgoing {
        files: vec![FileInfo {
            name,
            size: ENDLESS_FILE_BYTES,
            mime: "application/octet-stream".to_owned(),
        }],
        opened: vec![File::open(&path).unwrap()],
        hashes: Vec::new(),
    }
}

struct Nowhere;

impl Sinks for Nowhere {
    fn create(&mut self, _index: usize) -> io::Result<File> {
        File::options().write(true).open(NOWHERE)
    }

    fn keep(&mut self, _index: usize) -> io::Result<String> {
        Ok(NOWHERE.to_owned())
    }

    fn discard(&mut self, _index: usize) {}
}

struct Folder {
    root: PathBuf,
    discarded: Arc<AtomicUsize>,
}

impl Folder {
    fn path(&self, index: usize) -> PathBuf {
        self.root.join(format!("received {index}"))
    }
}

impl Sinks for Folder {
    fn create(&mut self, index: usize) -> io::Result<File> {
        File::create(self.path(index))
    }

    fn keep(&mut self, index: usize) -> io::Result<String> {
        Ok(self.path(index).display().to_string())
    }

    fn discard(&mut self, index: usize) {
        std::fs::remove_file(self.path(index)).ok();
        self.discarded.fetch_add(1, Ordering::Relaxed);
    }
}

fn send(from: &Side, to: &Side, outgoing: Outgoing) -> TransferId {
    from.transfers.send(
        to.handle.public_key(),
        outgoing.files,
        Box::new(ReadyFiles::new(outgoing.opened)),
    )
}

async fn accept_into_folder(side: &mut Side) -> (TransferId, Arc<AtomicUsize>, PathBuf) {
    let (transfer, files) = next_offer(side).await;
    assert!(!files.is_empty());
    let root = side.folder.join(format!("in-{transfer}"));
    std::fs::create_dir_all(&root).unwrap();
    let discarded = Arc::new(AtomicUsize::new(0));
    let sinks = Folder {
        root: root.clone(),
        discarded: Arc::clone(&discarded),
    };
    assert!(side.transfers.accept(transfer, Box::new(sinks)));
    (transfer, discarded, root)
}

async fn next_offer(side: &mut Side) -> (TransferId, Vec<FileInfo>) {
    loop {
        let event = time::timeout(WAIT, side.events.recv())
            .await
            .unwrap()
            .unwrap();
        if let TransferEvent::Offered {
            transfer, files, ..
        } = event
        {
            return (transfer, files);
        }
    }
}

async fn ended(side: &mut Side, transfer: TransferId) -> Outcome {
    loop {
        let event = time::timeout(TRANSFER_WAIT, side.events.recv())
            .await
            .unwrap()
            .unwrap();
        if let TransferEvent::Ended {
            transfer: which,
            outcome,
        } = event
            && which == transfer
        {
            return outcome;
        }
    }
}

async fn progressed_past(side: &mut Side, transfer: TransferId, bytes: u64) {
    loop {
        let event = time::timeout(WAIT, side.events.recv())
            .await
            .unwrap()
            .unwrap();
        match event {
            TransferEvent::Progress {
                transfer: which,
                done,
                ..
            } if which == transfer && done >= bytes => return,
            TransferEvent::Ended { outcome, .. } => panic!("ended early: {outcome:?}"),
            _ => {}
        }
    }
}

fn assert_received(root: &Path, hashes: &[[u8; 32]]) {
    for (index, hash) in hashes.iter().enumerate() {
        let path = root.join(format!("received {index}"));
        assert_eq!(&hash_of(&path), hash, "file {index} differs");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_few_hundred_megabytes_arrive_whole_and_quickly() {
    let (laptop, mut device) = paired("big").await;
    let outgoing = outgoing(&laptop, &[BIG_FILE_BYTES, 0, 1, 70_000]);
    let hashes = outgoing.hashes.clone();
    let total: u64 = outgoing.files.iter().map(|file| file.size).sum();
    let started = Instant::now();
    let transfer = send(&laptop, &device, outgoing);
    let (received, discarded, root) = accept_into_folder(&mut device).await;
    assert_eq!(received, transfer);
    assert_eq!(ended(&mut device, transfer).await, Outcome::Done);
    let took = started.elapsed();
    let mut laptop = laptop;
    assert_eq!(ended(&mut laptop, transfer).await, Outcome::Done);
    assert_received(&root, &hashes);
    assert_eq!(discarded.load(Ordering::Relaxed), 0);
    let rate = total as f64 / took.as_secs_f64() / 1e6;
    eprintln!("{total} bytes over the network link in {took:.2?}: {rate:.0} MB/s");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn small_messages_stay_prompt_during_a_big_transfer() {
    let (mut laptop, mut device) = paired("prompt").await;
    let transfer = send(&laptop, &device, endless(&laptop));
    let (offered, _) = next_offer(&mut device).await;
    assert!(device.transfers.accept(offered, Box::new(Nowhere)));
    progressed_past(&mut device, transfer, 16 * MIB).await;

    let mut slowest = [Duration::ZERO; 2];
    for round in 0..20 {
        let ping = format!("{{\"type\":\"kdeconnect.ping\",\"round\":{round}}}").into_bytes();
        let sent_at = Instant::now();
        assert!(
            laptop
                .handle
                .send(device.handle.public_key(), ping.clone())
                .await
                .unwrap()
        );
        let (heard, at) = time::timeout(WAIT, device.messages.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(heard, ping);
        slowest[0] = slowest[0].max(at - sent_at);

        let sent_at = Instant::now();
        assert!(
            device
                .handle
                .send(laptop.handle.public_key(), ping.clone())
                .await
                .unwrap()
        );
        let (heard, at) = time::timeout(WAIT, laptop.messages.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(heard, ping);
        slowest[1] = slowest[1].max(at - sent_at);
        time::sleep(Duration::from_millis(20)).await;
    }
    eprintln!(
        "slowest small message during the transfer: {:.1?} with it, {:.1?} against it",
        slowest[0], slowest[1]
    );
    assert!(slowest[0] < SLOW_SMALL_MESSAGE && slowest[1] < SLOW_SMALL_MESSAGE);
    assert!(laptop.transfers.cancel(transfer));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn either_side_can_cancel() {
    let (mut laptop, mut device) = paired("cancel").await;

    device.hold_chunks_after(PASSED_BEFORE_HOLDING_BYTES);
    let transfer = send(&laptop, &device, outgoing(&laptop, &[100 * MIB]));
    let (_, discarded, root) = accept_into_folder(&mut device).await;
    progressed_past(&mut device, transfer, 4 * MIB).await;
    assert!(device.transfers.cancel(transfer));
    assert_eq!(
        ended(&mut device, transfer).await,
        Outcome::Canceled { here: true }
    );
    assert_eq!(
        ended(&mut laptop, transfer).await,
        Outcome::Canceled { here: false }
    );
    assert_eq!(discarded.load(Ordering::Relaxed), 1);
    assert!(!root.join("received 0").exists());

    device.release_chunks();
    device.hold_chunks_after(PASSED_BEFORE_HOLDING_BYTES);
    let transfer = send(&laptop, &device, outgoing(&laptop, &[100 * MIB]));
    let (_, discarded, _) = accept_into_folder(&mut device).await;
    progressed_past(&mut laptop, transfer, 4 * MIB).await;
    assert!(laptop.transfers.cancel(transfer));
    assert_eq!(
        ended(&mut laptop, transfer).await,
        Outcome::Canceled { here: true }
    );
    assert_eq!(
        ended(&mut device, transfer).await,
        Outcome::Canceled { here: false }
    );
    assert_eq!(discarded.load(Ordering::Relaxed), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_refusal_for_space_reaches_the_sender() {
    let (mut laptop, mut device) = paired("refuse").await;
    let transfer = send(&laptop, &device, outgoing(&laptop, &[MIB]));
    let (offered, _) = next_offer(&mut device).await;
    assert!(
        device
            .transfers
            .refuse(offered, Refusal::NoSpace { free: 1234 })
    );
    assert_eq!(
        ended(&mut laptop, transfer).await,
        Outcome::Refused(Refusal::NoSpace { free: 1234 })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_transfer_moves_to_the_cable_and_back_without_starting_over() {
    let (mut laptop, mut device) = paired("moves").await;
    let outgoing = outgoing(&device, &[BIG_FILE_BYTES]);
    let hashes = outgoing.hashes.clone();
    let transfer = send(&device, &laptop, outgoing);
    let (_, discarded, root) = accept_into_folder(&mut laptop).await;

    laptop.hold_chunks_after(30 * MIB + PASSED_BEFORE_HOLDING_BYTES);
    progressed_past(&mut laptop, transfer, 30 * MIB).await;
    let over_cable = Arc::new(AtomicU64::new(0));
    let wire = plug_cable(&laptop, &device, Arc::clone(&over_cable)).await;
    time::sleep(LANE_CHECK_PASSED).await;
    laptop.release_chunks();
    time::timeout(WAIT, async {
        while over_cable.load(Ordering::Relaxed) < 20 * MIB {
            time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let before_the_pull = transferred(&mut laptop, transfer).await;
    assert!(before_the_pull < BIG_FILE_BYTES - 50 * MIB);

    wire.abort();
    wait_until_via(&laptop, Via::Network).await;
    wait_until_via(&device, Via::Network).await;

    assert_eq!(ended(&mut laptop, transfer).await, Outcome::Done);
    assert_eq!(ended(&mut device, transfer).await, Outcome::Done);
    assert_received(&root, &hashes);
    assert_eq!(discarded.load(Ordering::Relaxed), 0);
}

async fn transferred(side: &mut Side, transfer: TransferId) -> u64 {
    loop {
        let event = time::timeout(WAIT, side.events.recv())
            .await
            .unwrap()
            .unwrap();
        if let TransferEvent::Progress {
            transfer: which,
            done,
            ..
        } = event
            && which == transfer
        {
            return done;
        }
    }
}

fn send_update(laptop: &Side, device: &Side, app: &AppUpdate) -> (TransferId, [u8; 32]) {
    let path = laptop.folder.join("mars-link.apk");
    let hash = write_generated(&path, 16 * MIB, 99);
    let file = FileInfo {
        name: "mars-link.apk".to_owned(),
        size: 16 * MIB,
        mime: "application/vnd.android.package-archive".to_owned(),
    };
    let transfer = laptop.transfers.send_app_update(
        device.handle.public_key(),
        file,
        Box::new(ReadyFiles::new(vec![File::open(&path).unwrap()])),
        app.clone(),
    );
    (transfer, hash)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_app_update_says_so_and_waits_behind_other_transfers() {
    let (laptop, mut device) = paired("update").await;
    let user_transfer = send(&laptop, &device, outgoing(&laptop, &[BIG_FILE_BYTES]));
    let (accepted, _, _) = accept_into_folder(&mut device).await;
    assert_eq!(accepted, user_transfer);

    let app = AppUpdate {
        version_code: 466_000,
        sha256: "ab".repeat(32),
    };
    let (update_transfer, update_hash) = send_update(&laptop, &device, &app);
    let update_root = device.folder.join("update");
    std::fs::create_dir_all(&update_root).unwrap();

    let mut update_done_meanwhile = 0;
    let mut ends = Vec::new();
    while ends.len() < 2 {
        let event = time::timeout(TRANSFER_WAIT, device.events.recv())
            .await
            .unwrap()
            .unwrap();
        match event {
            TransferEvent::Offered {
                transfer, purpose, ..
            } => {
                assert_eq!(transfer, update_transfer);
                assert_eq!(purpose, Purpose::AppUpdate(app.clone()));
                let sinks = Folder {
                    root: update_root.clone(),
                    discarded: Arc::new(AtomicUsize::new(0)),
                };
                assert!(device.transfers.accept(transfer, Box::new(sinks)));
            }
            TransferEvent::Progress { transfer, done, .. }
                if transfer == update_transfer && ends.is_empty() =>
            {
                update_done_meanwhile = done;
            }
            TransferEvent::Ended { transfer, outcome } => {
                assert_eq!(outcome, Outcome::Done);
                ends.push(transfer);
            }
            _ => {}
        }
    }
    assert_eq!(ends, [user_transfer, update_transfer]);
    assert!(
        update_done_meanwhile < 4 * MIB,
        "the update took {update_done_meanwhile} bytes beside the user's transfer"
    );
    assert_eq!(hash_of(&update_root.join("received 0")), update_hash);
}
