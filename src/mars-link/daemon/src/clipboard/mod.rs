mod known;
mod offer;
mod pictures;
mod selection;
mod wayland;

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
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
use tokio::sync::OwnedSemaphorePermit;
use tokio::sync::Semaphore;
use tokio::sync::mpsc;
use tokio::task;

use self::known::Arrival;
use self::known::Copied;
use self::known::Fingerprint;
use self::known::Known;
use self::known::Resolved;
use self::known::Saved;
use self::known::UNKNOWN_TIME;
use self::offer::Offer;
use self::pictures::MemorySink;
use self::selection::Selected;
use self::selection::Selection;
use crate::devices::Devices;
use crate::packet::CLIPBOARD;
use crate::packet::CLIPBOARD_CONNECT;
use crate::packet::Packet;
use crate::packet::TEXT;
use crate::state_files::read_json;
use crate::state_files::runtime_file;
use crate::state_files::write_private_json;

const LONGEST_TEXT: usize = 1 << 20;
const LARGEST_PICTURE: usize = 16 << 20;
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
    offered_at_ms: u64,
}

impl PictureOffer {
    pub(crate) fn now(
        transfer: TransferId,
        peer: PublicKey,
        files: Vec<FileInfo>,
        copy: ClipboardCopy,
    ) -> Self {
        Self {
            transfer,
            peer,
            files,
            copy,
            offered_at_ms: now_ms(),
        }
    }
}

struct Arriving {
    peer: PublicKey,
    mime: String,
    size: u64,
    arrival: Arrival,
    memory: File,
}

struct Picture {
    mime: String,
    bytes: Vec<u8>,
    hash: Fingerprint,
}

impl Picture {
    async fn hashed(mime: String, bytes: Vec<u8>) -> Option<Self> {
        let hashing = task::spawn_blocking(move || (known::picture_hash(&bytes), bytes));
        let (hash, bytes) = hashing.await.ok()?;
        Some(Self { mime, bytes, hash })
    }
}

enum Clip {
    Text(String),
    Picture(Picture),
}

impl Clip {
    fn copied(&self) -> Copied {
        match self {
            Self::Text(text) => Copied::Text(text.clone()),
            Self::Picture(picture) => Copied::Picture {
                mime: picture.mime.clone(),
                hash: picture.hash,
            },
        }
    }
}

struct FromDevice {
    peer: PublicKey,
    clip: Clip,
    arrival: Arrival,
    _room: Option<OwnedSemaphorePermit>,
}

enum Job {
    Selected { selected: Selected, at_ms: u64 },
    FromDevice(FromDevice),
    PictureOffered(PictureOffer),
    Linked(PublicKey),
}

struct Worker {
    node: NodeHandle,
    devices: Devices,
    transfers: Transfers,
    selection: Selection,
    selected: u64,
    arriving: Arc<Mutex<HashMap<TransferId, Arriving>>>,
    sending: HashMap<PublicKey, TransferId>,
    known: Known,
    saved: Saved,
    saved_file: Option<PathBuf>,
}

impl Clipboard {
    pub(crate) fn start(node: NodeHandle, devices: Devices, transfers: Transfers) -> Self {
        let (jobs, heard) = mpsc::unbounded_channel();
        let arriving = Arc::default();
        let saved_file = runtime_file(SAVED_FILE);
        let saved = saved_file.as_deref().map(load_saved).unwrap_or_default();
        let (selection, changes) = Selection::follow();
        let worker = Worker {
            node,
            devices: devices.clone(),
            transfers,
            selection,
            selected: 0,
            arriving: Arc::clone(&arriving),
            sending: HashMap::new(),
            known: Known::restored(saved),
            saved,
            saved_file,
        };
        tokio::spawn(worker.run(heard));
        tokio::spawn(watch(changes, jobs.clone()));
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
                Job::Selected { selected, at_ms } => self.selected(selected, at_ms).await,
                Job::FromDevice(from) => self.take_device_copy(from).await,
                Job::PictureOffered(offer) => self.picture_offered(offer).await,
                Job::Linked(peer) => self.linked(peer).await,
            }
            self.save_if_changed();
        }
    }

    async fn selected(&mut self, selected: Selected, at_ms: u64) {
        self.selected = selected.id;
        if selected.offer == Offer::Ours {
            return;
        }
        self.known
            .noticed(selected.offer, at_ms, selected.already_there);
        let targets = self.targets(None).await;
        if targets.is_empty() {
            return;
        }
        let (resolved, clip) = self.resolve_unread().await;
        if let (Resolved::Changed, Some(clip)) = (resolved, clip) {
            self.share(&clip, &targets).await;
        }
    }

    async fn take_device_copy(&mut self, from: FromDevice) {
        if from.arrival.connect {
            self.resolve_unread().await;
        }
        if !self.known.arrived(from.clip.copied(), from.arrival) {
            log::debug!("a copy from {} isn't newer than the one here", from.peer);
            return;
        }
        match &from.clip {
            Clip::Text(text) => self.selection.set_text(text),
            Clip::Picture(picture) => self.selection.set_picture(&picture.mime, &picture.bytes),
        }
        let targets = self.targets(Some(from.peer)).await;
        self.share(&from.clip, &targets).await;
    }

    async fn picture_offered(&mut self, offer: PictureOffer) {
        let PictureOffer {
            transfer,
            peer,
            files,
            copy,
            offered_at_ms,
        } = offer;
        let arrival = Arrival {
            timestamp: copy.timestamp,
            connect: copy.connect,
            offered_at_ms,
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
                let Some(picture) = self.read_picture(mime).await else {
                    return;
                };
                if picture.hash == hash {
                    let copy = ClipboardCopy {
                        timestamp: changed_at_ms,
                        connect: true,
                    };
                    self.send_picture(&[peer], &picture, copy);
                }
            }
        }
    }

    async fn resolve_unread(&mut self) -> (Resolved, Option<Clip>) {
        let Some(offer) = self.known.unread().cloned() else {
            return (Resolved::Same, None);
        };
        let clip = self.read_clip(offer).await;
        let resolved = self.known.resolve(clip.as_ref().map(Clip::copied));
        (resolved, clip)
    }

    async fn share(&mut self, clip: &Clip, targets: &[PublicKey]) {
        for peer in targets {
            self.stop_sending(peer);
        }
        let timestamp = self.known.changed_at_ms();
        match clip {
            Clip::Text(text) => {
                let body = json!({ "text": text, "timestamp": timestamp });
                let packet = Packet::new(CLIPBOARD, body).to_bytes();
                for &peer in targets {
                    self.node.send(peer, packet.clone()).await.ok();
                }
            }
            Clip::Picture(picture) => {
                let copy = ClipboardCopy {
                    timestamp,
                    connect: false,
                };
                self.send_picture(targets, picture, copy);
            }
        }
    }

    fn stop_sending(&mut self, peer: &PublicKey) {
        if let Some(before) = self.sending.remove(peer)
            && self.transfers.cancel(before)
        {
            log::debug!("a copied picture on its way to {peer} gave way to a newer copy");
        }
    }

    fn send_picture(&mut self, targets: &[PublicKey], picture: &Picture, copy: ClipboardCopy) {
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
            self.sending.insert(peer, transfer);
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

    async fn read_clip(&self, offer: Offer) -> Option<Clip> {
        match offer {
            Offer::Nothing | Offer::Ours | Offer::Secret => None,
            Offer::Text(mime) => {
                let bytes = self.read(&mime, LONGEST_TEXT).await?;
                String::from_utf8(bytes).ok().map(Clip::Text)
            }
            Offer::Picture(mime) => self.read_picture(mime).await.map(Clip::Picture),
        }
    }

    async fn read_picture(&self, mime: String) -> Option<Picture> {
        let bytes = self.read(&mime, LARGEST_PICTURE).await?;
        Picture::hashed(mime, bytes).await
    }

    async fn read(&self, mime: &str, largest: usize) -> Option<Vec<u8>> {
        self.selection
            .read(self.selected, mime, largest)
            .await
            .inspect_err(|error| log::debug!("reading the clipboard: {error}"))
            .ok()
            .flatten()
    }

    fn save_if_changed(&mut self) {
        let saved = self.known.saved();
        if saved == self.saved {
            return;
        }
        self.saved = saved;
        let Some(file) = &self.saved_file else {
            return;
        };
        if let Err(error) = write_private_json(file, &saved) {
            log::warn!("clipboard: {SAVED_FILE} could not be written: {error}");
        }
    }
}

async fn watch(mut changes: mpsc::UnboundedReceiver<Selected>, jobs: mpsc::UnboundedSender<Job>) {
    while let Some(selected) = changes.recv().await {
        let at_ms = now_ms();
        if jobs.send(Job::Selected { selected, at_ms }).is_err() {
            return;
        }
    }
}

async fn picture_arrived(jobs: mpsc::UnboundedSender<Job>, arriving: Arriving) {
    let Arriving {
        peer,
        mime,
        size,
        arrival,
        memory,
    } = arriving;
    let read = task::spawn_blocking(move || pictures::read_all(&memory, size)).await;
    let Ok(Ok(bytes)) = read else {
        log::warn!("a copied picture from {peer} couldn't be read back");
        return;
    };
    let Some(picture) = Picture::hashed(mime, bytes).await else {
        return;
    };
    let from = FromDevice {
        peer,
        clip: Clip::Picture(picture),
        arrival,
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
    Ok(Packet::new(TEXT, json!({ "text": text })).to_bytes())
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
        offered_at_ms: now_ms(),
    };
    Some((text.to_owned(), arrival))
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
        assert!(arrival.timestamp == UNKNOWN_TIME && !arrival.connect);
        let (_, arrival) =
            text_arrival(CLIPBOARD_CONNECT, &json!({ "text": "hi", "timestamp": 42 }))
                .expect("a link-open copy");
        assert!(arrival.timestamp == 42 && arrival.connect);
    }

    #[test]
    fn empty_huge_or_old_style_bodies_are_dropped() {
        assert!(text_arrival(CLIPBOARD, &json!({ "text": "" })).is_none());
        assert!(text_arrival(CLIPBOARD, &json!({ "content": "from an old app" })).is_none());
        let huge = "a".repeat(LONGEST_TEXT + 1);
        assert!(text_arrival(CLIPBOARD, &json!({ "text": huge })).is_none());
    }

    #[test]
    fn sent_text_has_its_own_packet() {
        let packet = text_packet("note").expect("fits");
        let packet: Packet = serde_json::from_slice(&packet).expect("a packet");
        assert_eq!(packet.kind, TEXT);
        assert_eq!(packet.body, json!({ "text": "note" }));
        assert!(text_packet("").is_err());
    }
}
