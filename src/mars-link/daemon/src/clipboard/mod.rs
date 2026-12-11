mod known;
mod pictures;
mod wayland;

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use mars_link_core::DeviceView;
use mars_link_core::NodeHandle;
use mars_link_core::lock;
use mars_link_files::ClipboardCopy;
use mars_link_files::FileInfo;
use mars_link_files::Outcome;
use mars_link_files::ReadyFiles;
use mars_link_files::Refusal;
use mars_link_files::TransferId;
use mars_link_files::Transfers;
use mars_link_proto::PublicKey;
use serde_json::Value;
use serde_json::json;
use tokio::io::AsyncBufReadExt;
use tokio::io::BufReader;
use tokio::sync::OwnedSemaphorePermit;
use tokio::sync::Semaphore;
use tokio::sync::mpsc;
use tokio::time;

use self::known::Arrival;
use self::known::Copied;
use self::known::Known;
use self::known::Resolved;
use self::known::Saved;
use self::known::UNKNOWN_TIME;
use self::pictures::MemorySink;
use self::wayland::LARGEST_PICTURE;
use self::wayland::LONGEST_TEXT;
use self::wayland::Offer;
use self::wayland::TEXT_TYPE;
use crate::devices::Devices;
use crate::packet::CLIPBOARD;
use crate::packet::CLIPBOARD_CONNECT;
use crate::packet::Packet;
use crate::state_files::read_json;
use crate::state_files::write_private_json;

const WATCHER_RESTART: Duration = Duration::from_secs(5);
const MOST_WAITING_TEXTS: usize = 16;
const SAVED_FILE: &str = "clipboard.json";

#[derive(Clone)]
pub(crate) struct Clipboard {
    jobs: mpsc::UnboundedSender<Job>,
    devices: Devices,
    arriving: Arc<Mutex<HashMap<TransferId, Arriving>>>,
    room_for_texts: Arc<Semaphore>,
}

pub(crate) struct PictureOffer {
    pub(crate) transfer: TransferId,
    pub(crate) peer: PublicKey,
    pub(crate) files: Vec<FileInfo>,
    pub(crate) copy: ClipboardCopy,
}

struct Arriving {
    peer: PublicKey,
    mime: String,
    size: u64,
    arrival: Arrival,
    offered_at_ms: u64,
    memory: File,
}

struct Picture {
    mime: String,
    bytes: Vec<u8>,
}

enum Clip {
    Text(String),
    Picture(Picture),
}

impl Clip {
    fn copied(&self) -> Copied {
        match self {
            Self::Text(text) => Copied::Text(text.clone()),
            Self::Picture(picture) => Copied::picture(&picture.mime, &picture.bytes),
        }
    }
}

struct FromDevice {
    peer: PublicKey,
    clip: Clip,
    arrival: Arrival,
    arrived_at_ms: u64,
    _room: Option<OwnedSemaphorePermit>,
}

enum Job {
    Watched {
        offer: Offer,
        noticed_at_ms: u64,
        starting: bool,
    },
    FromDevice(FromDevice),
    PictureOffered(PictureOffer),
    Linked(PublicKey),
}

struct Worker {
    node: NodeHandle,
    devices: Devices,
    transfers: Transfers,
    arriving: Arc<Mutex<HashMap<TransferId, Arriving>>>,
    known: Known,
    saved: Saved,
    saved_file: PathBuf,
}

impl Clipboard {
    pub(crate) fn start(
        node: NodeHandle,
        devices: Devices,
        transfers: Transfers,
        state_dir: &Path,
    ) -> Self {
        let (jobs, heard) = mpsc::unbounded_channel();
        let arriving = Arc::default();
        let saved_file = state_dir.join(SAVED_FILE);
        let saved = load_saved(&saved_file);
        let worker = Worker {
            node,
            devices: devices.clone(),
            transfers,
            arriving: Arc::clone(&arriving),
            known: Known::restored(saved),
            saved,
            saved_file,
        };
        tokio::spawn(worker.run(heard));
        tokio::spawn(watch(jobs.clone()));
        Self {
            jobs,
            devices,
            arriving,
            room_for_texts: Arc::new(Semaphore::new(MOST_WAITING_TEXTS)),
        }
    }

    pub(crate) fn on_packet(&self, peer: PublicKey, packet: &Packet) {
        let Some((text, arrival)) = text_arrival(&packet.kind, &packet.body) else {
            log::debug!("{peer} sent a {} that doesn't add up", packet.kind);
            return;
        };
        let Ok(room) = Arc::clone(&self.room_for_texts).try_acquire_owned() else {
            log::debug!("{peer} sends copies faster than the clipboard takes them; dropped");
            return;
        };
        let from = FromDevice {
            peer,
            clip: Clip::Text(text),
            arrival,
            arrived_at_ms: now_ms(),
            _room: Some(room),
        };
        self.jobs.send(Job::FromDevice(from)).ok();
    }

    pub(crate) fn on_linked(&self, peer: PublicKey) {
        if self.devices.supports(&peer.to_string(), CLIPBOARD) {
            self.jobs.send(Job::Linked(peer)).ok();
        }
    }

    pub(crate) fn offered(&self, offer: PictureOffer) {
        self.jobs.send(Job::PictureOffered(offer)).ok();
    }

    pub(crate) fn ended(&self, transfer: TransferId, outcome: Outcome) -> bool {
        let Some(arriving) = lock(&self.arriving).remove(&transfer) else {
            return false;
        };
        if outcome == Outcome::Done {
            tokio::spawn(picture_arrived(self.jobs.clone(), arriving));
        } else {
            log::debug!("a copied picture from {} ended: {outcome:?}", arriving.peer);
        }
        true
    }
}

impl Worker {
    async fn run(mut self, mut jobs: mpsc::UnboundedReceiver<Job>) {
        while let Some(job) = jobs.recv().await {
            match job {
                Job::Watched {
                    offer,
                    noticed_at_ms,
                    starting,
                } => {
                    self.known.noticed(offer, noticed_at_ms, starting);
                    self.watched(noticed_at_ms).await;
                }
                Job::FromDevice(from) => self.take_device_copy(from).await,
                Job::PictureOffered(offer) => self.picture_offered(offer).await,
                Job::Linked(peer) => self.linked(peer).await,
            }
            self.save_if_changed();
        }
    }

    async fn watched(&mut self, noticed_at_ms: u64) {
        let targets = self.targets(None).await;
        if targets.is_empty() {
            return;
        }
        let (resolved, clip) = self.resolve_unread().await;
        if let (Resolved::Changed, Some(clip)) = (resolved, clip) {
            self.share(&clip, noticed_at_ms, &targets).await;
        }
    }

    async fn take_device_copy(&mut self, from: FromDevice) {
        self.resolve_unread().await;
        if self.known.changed_here_since(from.arrived_at_ms) {
            log::debug!("a copy from {} lost to a newer one here", from.peer);
            return;
        }
        let now = now_ms();
        if !self.known.arrived(from.clip.copied(), from.arrival, now) {
            return;
        }
        match &from.clip {
            Clip::Text(text) => wayland::set(TEXT_TYPE, text.as_bytes()).await,
            Clip::Picture(picture) => wayland::set(&picture.mime, &picture.bytes).await,
        }
        let targets = self.targets(Some(from.peer)).await;
        self.share(&from.clip, now, &targets).await;
    }

    async fn picture_offered(&mut self, offer: PictureOffer) {
        let PictureOffer {
            transfer,
            peer,
            files,
            copy,
        } = offer;
        let arrival = Arrival {
            timestamp: copy.timestamp,
            connect: copy.connect,
        };
        if arrival.connect {
            self.resolve_unread().await;
        }
        let taken = pictures::takes(&files).filter(|_| self.known.wants(arrival));
        let Some(file) = taken else {
            self.decline(transfer, peer);
            return;
        };
        let (sink, memory) = match MemorySink::new() {
            Ok(made) => made,
            Err(error) => {
                log::warn!("no room in memory for a copied picture: {error}");
                self.decline(transfer, peer);
                return;
            }
        };
        let arriving = Arriving {
            peer,
            mime: file.mime.clone(),
            size: file.size,
            arrival,
            offered_at_ms: now_ms(),
            memory,
        };
        let mut waiting = lock(&self.arriving);
        if self.transfers.accept(transfer, Box::new(sink)) {
            waiting.insert(transfer, arriving);
        }
    }

    fn decline(&self, transfer: TransferId, peer: PublicKey) {
        if self.transfers.refuse(transfer, Refusal::Declined) {
            log::debug!("declined a copied picture from {peer}: not newer, or not one picture");
        }
    }

    async fn linked(&mut self, peer: PublicKey) {
        self.resolve_unread().await;
        let Some((copied, changed_at_ms)) =
            self.known.latest().map(|(copied, at)| (copied.clone(), at))
        else {
            return;
        };
        match copied {
            Copied::Text(text) => {
                let body = json!({ "text": text, "timestamp": changed_at_ms });
                let packet = Packet::new(CLIPBOARD_CONNECT, body).to_bytes();
                self.node.send(peer, packet).await.ok();
            }
            Copied::Picture { mime, hash } => {
                let Ok(Some(bytes)) = wayland::read(&mime, LARGEST_PICTURE).await else {
                    return;
                };
                if known::picture_hash(&bytes) == hash {
                    let copy = ClipboardCopy {
                        timestamp: changed_at_ms,
                        connect: true,
                    };
                    self.send_picture(&[peer], &Picture { mime, bytes }, copy);
                }
            }
        }
    }

    async fn resolve_unread(&mut self) -> (Resolved, Option<Clip>) {
        let Some(offer) = self.known.unread().cloned() else {
            return (Resolved::Same, None);
        };
        let clip = read_offered(offer).await;
        let resolved = self.known.resolve(clip.as_ref().map(Clip::copied));
        (resolved, clip)
    }

    async fn share(&self, clip: &Clip, changed_at_ms: u64, targets: &[PublicKey]) {
        match clip {
            Clip::Text(text) => {
                let packet = Packet::new(CLIPBOARD, json!({ "text": text })).to_bytes();
                for &peer in targets {
                    self.node.send(peer, packet.clone()).await.ok();
                }
            }
            Clip::Picture(picture) => {
                let copy = ClipboardCopy {
                    timestamp: changed_at_ms,
                    connect: false,
                };
                self.send_picture(targets, picture, copy);
            }
        }
    }

    fn send_picture(&self, targets: &[PublicKey], picture: &Picture, copy: ClipboardCopy) {
        if targets.is_empty() {
            return;
        }
        let memory = match pictures::in_memory(&picture.bytes) {
            Ok(memory) => memory,
            Err(error) => {
                log::warn!("a copied picture couldn't be held in memory: {error}");
                return;
            }
        };
        for &peer in targets {
            let Ok(source) = memory.try_clone() else {
                continue;
            };
            let file = pictures::described(&picture.mime, picture.bytes.len());
            let source = Box::new(ReadyFiles::new(vec![source]));
            let transfer = self.transfers.send_clipboard(peer, file, source, copy);
            log::debug!("sending a copied picture to {peer} as transfer {transfer}");
        }
    }

    async fn targets(&self, except: Option<PublicKey>) -> Vec<PublicKey> {
        let Ok(views) = self.node.devices().await else {
            return Vec::new();
        };
        views
            .into_iter()
            .filter(DeviceView::is_linked)
            .filter(|view| self.devices.supports(&view.key, CLIPBOARD))
            .filter_map(|view| view.key.parse::<PublicKey>().ok())
            .filter(|key| except != Some(*key))
            .collect()
    }

    fn save_if_changed(&mut self) {
        let saved = self.known.saved();
        if saved == self.saved {
            return;
        }
        self.saved = saved;
        if let Err(error) = write_private_json(&self.saved_file, &saved) {
            log::warn!("clipboard: {SAVED_FILE} could not be written: {error}");
        }
    }
}

async fn watch(jobs: mpsc::UnboundedSender<Job>) {
    let mut first_start = true;
    loop {
        if let Err(error) = follow_watcher(&jobs, &mut first_start).await {
            log::warn!("the clipboard watcher: {error}");
        }
        if jobs.is_closed() {
            return;
        }
        time::sleep(WATCHER_RESTART).await;
    }
}

async fn follow_watcher(
    jobs: &mpsc::UnboundedSender<Job>,
    first_start: &mut bool,
) -> io::Result<()> {
    let (_watcher, output) = wayland::watch_types()?;
    let mut lines = BufReader::new(output).lines();
    while let Some(types) = lines.next_line().await? {
        let job = Job::Watched {
            offer: wayland::choose(&types),
            noticed_at_ms: now_ms(),
            starting: std::mem::take(first_start),
        };
        if jobs.send(job).is_err() {
            break;
        }
    }
    Ok(())
}

async fn picture_arrived(jobs: mpsc::UnboundedSender<Job>, arriving: Arriving) {
    let Arriving {
        peer,
        mime,
        size,
        arrival,
        offered_at_ms,
        memory,
    } = arriving;
    let read = tokio::task::spawn_blocking(move || pictures::read_all(&memory, size)).await;
    let Ok(Ok(bytes)) = read else {
        log::warn!("a copied picture from {peer} couldn't be read back");
        return;
    };
    let from = FromDevice {
        peer,
        clip: Clip::Picture(Picture { mime, bytes }),
        arrival,
        arrived_at_ms: offered_at_ms,
        _room: None,
    };
    jobs.send(Job::FromDevice(from)).ok();
}

fn load_saved(file: &Path) -> Saved {
    match read_json::<Saved>(file) {
        Ok(saved) => saved.unwrap_or_default(),
        Err(error) => {
            log::warn!("clipboard: {SAVED_FILE} could not be read: {error}");
            Saved::default()
        }
    }
}

pub(crate) fn text_packet(text: &str) -> Result<Vec<u8>, String> {
    if text.is_empty() {
        return Err("there is no text to send".to_owned());
    }
    if text.len() > LONGEST_TEXT {
        return Err("text over 1 MiB stays on the laptop".to_owned());
    }
    Ok(Packet::new(CLIPBOARD, json!({ "text": text, "announce": true })).to_bytes())
}

fn text_arrival(kind: &str, body: &Value) -> Option<(String, Arrival)> {
    let text = body
        .get("text")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty() && text.len() <= LONGEST_TEXT)?;
    let arrival = Arrival {
        timestamp: body
            .get("timestamp")
            .and_then(Value::as_u64)
            .unwrap_or(UNKNOWN_TIME),
        connect: kind == CLIPBOARD_CONNECT,
    };
    Some((text.to_owned(), arrival))
}

async fn read_offered(offer: Offer) -> Option<Clip> {
    if matches!(offer, Offer::Nothing | Offer::Secret) || !still_offered(&offer).await {
        return None;
    }
    let clip = read_clip(&offer).await?;
    still_offered(&offer).await.then_some(clip)
}

async fn still_offered(offer: &Offer) -> bool {
    wayland::offered().await.is_ok_and(|now| now == *offer)
}

async fn read_clip(offer: &Offer) -> Option<Clip> {
    let read = match offer {
        Offer::Nothing | Offer::Secret => return None,
        Offer::Text => wayland::read_text().await.map(|text| text.map(Clip::Text)),
        Offer::Picture(mime) => wayland::read(mime, LARGEST_PICTURE).await.map(|bytes| {
            bytes.map(|bytes| {
                Clip::Picture(Picture {
                    mime: mime.clone(),
                    bytes,
                })
            })
        }),
    };
    read.inspect_err(|error| log::debug!("reading the clipboard: {error}"))
        .ok()
        .flatten()
}

fn now_ms() -> u64 {
    let since_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_from_a_device_is_read_from_its_packet() {
        let (text, arrival) =
            text_arrival(CLIPBOARD, &json!({ "text": "hello" })).expect("a live copy");
        assert_eq!(text, "hello");
        assert_eq!(
            arrival,
            Arrival {
                timestamp: UNKNOWN_TIME,
                connect: false
            }
        );
        let (_, arrival) =
            text_arrival(CLIPBOARD_CONNECT, &json!({ "text": "hi", "timestamp": 42 }))
                .expect("a link-open copy");
        assert_eq!(
            arrival,
            Arrival {
                timestamp: 42,
                connect: true
            }
        );
    }

    #[test]
    fn empty_huge_or_old_style_bodies_are_dropped() {
        assert!(text_arrival(CLIPBOARD, &json!({ "text": "" })).is_none());
        assert!(text_arrival(CLIPBOARD, &json!({ "content": "from an old app" })).is_none());
        let huge = "a".repeat(LONGEST_TEXT + 1);
        assert!(text_arrival(CLIPBOARD, &json!({ "text": huge })).is_none());
    }

    #[test]
    fn send_text_announces_itself() {
        let packet = text_packet("note").expect("fits");
        let packet: Packet = serde_json::from_slice(&packet).expect("a packet");
        assert_eq!(packet.kind, CLIPBOARD);
        assert_eq!(packet.body, json!({ "text": "note", "announce": true }));
        assert!(text_packet("").is_err());
    }
}
