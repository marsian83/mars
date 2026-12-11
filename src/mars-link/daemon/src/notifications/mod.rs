mod asks;
mod icons;
mod note;
mod replies;
mod server;
mod shown;

use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Instant;

use futures_lite::StreamExt;
use mars_link_core::NodeHandle;
use mars_link_proto::PublicKey;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use zbus::Connection;

use self::asks::IconAsks;
use self::icons::IconName;
use self::icons::Icons;
use self::note::DeviceNote;
use self::note::device_action;
use self::replies::Replies;
use self::server::Server;
use self::shown::Book;
use self::shown::ServerChange;
use self::shown::Shown;
use crate::Radios;
use crate::devices::Devices;
use crate::packet::NOTIFICATION;
use crate::packet::NOTIFICATION_ACTION;
use crate::packet::NOTIFICATION_ACTIVE;
use crate::packet::NOTIFICATION_DISMISS;
use crate::packet::NOTIFICATION_ICON;
use crate::packet::NOTIFICATION_ICON_ASK;
use crate::packet::NOTIFICATION_REMOVED;
use crate::packet::NOTIFICATION_REPLIED;
use crate::packet::NOTIFICATION_REPLY;
use crate::packet::NOTIFICATION_RESEND;
use crate::packet::Packet;
use crate::state_files::read_json;
use crate::state_files::runtime_file;
use crate::state_files::write_private_json;

const KEPT_FILE: &str = "notifications.json";
const QUEUE: usize = 256;
const DISMISSED_BY_USER: u32 = 2;
const LONGEST_REPLY: usize = 4000;
const LONGEST_REPLY_ERROR: usize = 200;
const UNNAMED_DEVICE: &str = "a device";
const TAKES_NO_REPLY: &str = "This notification no longer takes a reply";

enum Told {
    Posted,
    Removed,
    Active,
    Icon,
    Replied,
}

impl Told {
    fn of(kind: &str) -> Option<Self> {
        Some(match kind {
            NOTIFICATION => Self::Posted,
            NOTIFICATION_REMOVED => Self::Removed,
            NOTIFICATION_ACTIVE => Self::Active,
            NOTIFICATION_ICON => Self::Icon,
            NOTIFICATION_REPLIED => Self::Replied,
            _ => return None,
        })
    }
}

enum Event {
    Told {
        peer: PublicKey,
        told: Told,
        body: Value,
    },
    Linked(PublicKey),
    Forgotten(String),
}

#[derive(Clone)]
pub(crate) struct Notifications {
    events: mpsc::Sender<Event>,
    missed: Arc<AtomicBool>,
}

impl Notifications {
    pub(crate) fn start(
        bus: Connection,
        node: NodeHandle,
        devices: &Devices,
        state_dir: &Path,
        radios: Radios,
    ) -> Self {
        let (events, received) = mpsc::channel(QUEUE);
        let forgetting = events.clone();
        devices.on_forget(move |device| {
            forgetting
                .try_send(Event::Forgotten(device.to_owned()))
                .ok();
        });
        let missed = Arc::new(AtomicBool::new(false));
        let parts = MirrorParts {
            missed: Arc::clone(&missed),
            node,
            devices: devices.clone(),
            file: kept_file(radios),
            icons: Icons::new(state_dir),
        };
        tokio::spawn(async move {
            match Server::connect(&bus).await {
                Ok(server) => Mirror::new(server, parts).run(received).await,
                Err(error) => log::warn!("device notifications can't reach the desktop: {error}"),
            }
        });
        Self { events, missed }
    }

    pub(crate) fn handles(kind: &str) -> bool {
        Told::of(kind).is_some()
    }

    pub(crate) fn on_packet(&self, peer: PublicKey, kind: &str, body: Value) {
        let Some(told) = Told::of(kind) else {
            return;
        };
        let event = Event::Told { peer, told, body };
        if self.events.try_send(event).is_err() {
            self.missed.store(true, Ordering::Relaxed);
            log::debug!("{peer} sent {kind} faster than notifications keep up; dropped");
        }
    }

    pub(crate) fn on_linked(&self, peer: PublicKey) {
        self.events.try_send(Event::Linked(peer)).ok();
    }
}

fn kept_file(radios: Radios) -> Option<PathBuf> {
    radios.on().then(|| runtime_file(KEPT_FILE)).flatten()
}

struct MirrorParts {
    missed: Arc<AtomicBool>,
    node: NodeHandle,
    devices: Devices,
    file: Option<PathBuf>,
    icons: Icons,
}

struct Mirror {
    missed: Arc<AtomicBool>,
    server: Server,
    node: NodeHandle,
    devices: Devices,
    file: Option<PathBuf>,
    book: Book,
    icons: Icons,
    asks: IconAsks,
    replies: Replies,
    resend_owed: bool,
}

impl Mirror {
    fn new(server: Server, parts: MirrorParts) -> Self {
        let book: Book = parts
            .file
            .as_deref()
            .and_then(|file| {
                read_json(file)
                    .inspect_err(|error| log::warn!("{KEPT_FILE} could not be read: {error}"))
                    .ok()
                    .flatten()
            })
            .unwrap_or_default();
        Self {
            missed: parts.missed,
            server,
            node: parts.node,
            devices: parts.devices,
            file: parts.file,
            book,
            icons: parts.icons,
            asks: IconAsks::default(),
            replies: Replies::default(),
            resend_owed: false,
        }
    }

    async fn run(mut self, mut events: mpsc::Receiver<Event>) {
        let (signals, owners) = (
            self.server.signals().await,
            self.server.owner_changes().await,
        );
        let (Ok(mut signals), Ok(mut owners)) = (signals, owners) else {
            log::warn!("device notifications can't follow the desktop's notifications");
            return;
        };
        let owner = self.server.owner().await;
        self.served_by(&owner).await;
        loop {
            tokio::select! {
                Some(event) = events.recv() => {
                    self.on_event(event).await;
                    if events.is_empty() && self.missed.swap(false, Ordering::Relaxed) {
                        self.ask_to_resend().await;
                    }
                }
                Some(message) = signals.invoked.next() => {
                    if let Ok((id, action)) = message.body().deserialize::<(u32, String)>() {
                        self.invoked(id, &action).await;
                    }
                }
                Some(message) = signals.replied.next() => {
                    if let Ok((id, text)) = message.body().deserialize::<(u32, String)>() {
                        self.replied_on_laptop(id, &text).await;
                    }
                }
                Some(message) = signals.closed.next() => {
                    if let Ok((id, reason)) = message.body().deserialize::<(u32, u32)>() {
                        self.closed(id, reason).await;
                    }
                }
                (device, key) = self.replies.next_overdue() => {
                    self.reply_overdue(&device, &key).await;
                }
                Some(owner) = owners.next() => {
                    let owner = owner.as_ref().map_or_else(String::new, ToString::to_string);
                    self.served_by(&owner).await;
                }
            }
        }
    }

    async fn served_by(&mut self, owner: &str) {
        if let ServerChange::New { lost_notes } = self.book.served_by(owner) {
            self.asks.clear();
            self.resend_owed |= lost_notes;
            self.save();
        }
        if self.resend_owed && !owner.is_empty() {
            self.resend_owed = false;
            self.ask_to_resend().await;
        }
    }

    async fn ask_to_resend(&self) {
        let Ok(views) = self.node.devices().await else {
            return;
        };
        for view in views {
            if !view.is_linked() || !self.devices.supports(&view.key, NOTIFICATION_RESEND) {
                continue;
            }
            if let Ok(peer) = view.key.parse::<PublicKey>() {
                self.send(peer, NOTIFICATION_RESEND, json!({})).await;
            }
        }
    }

    async fn on_event(&mut self, event: Event) {
        match event {
            Event::Told { peer, told, body } => match told {
                Told::Posted => self.posted(peer, &body).await,
                Told::Removed => self.removed(peer, &body).await,
                Told::Active => self.active(peer, &body).await,
                Told::Icon => self.icon_sent(peer, &body).await,
                Told::Replied => self.replied_on_device(peer, &body).await,
            },
            Event::Linked(peer) => self.asks.drop_device(&peer.to_string()),
            Event::Forgotten(device) => self.forget(&device).await,
        }
    }

    async fn posted(&mut self, peer: PublicKey, body: &Value) {
        let Some(note) = DeviceNote::read(body) else {
            log::debug!("{peer} sent a notification that doesn't read");
            return;
        };
        let device = peer.to_string();
        let fingerprint = note.fingerprint();
        if self
            .book
            .was_dismissed(&device, &note.key, &fingerprint, note.posted)
        {
            if note.clearable {
                self.send(peer, NOTIFICATION_DISMISS, json!({ "key": note.key }))
                    .await;
            }
            return;
        }
        if let Some(shown) = self.book.shown_mut(&device, &note.key)
            && shown.fingerprint == fingerprint
        {
            shown.clearable = note.clearable;
            shown.posted = note.posted;
            shown.note = Some(note);
            return;
        }
        let shown = self.book.shown(&device, &note.key);
        let replaces = shown.map_or(0, |shown| shown.id);
        if !self.book.has_room(&device, &note.key) {
            log::debug!("{peer} shows too many notifications; one more dropped");
            return;
        }
        self.show(peer, note, replaces, None).await;
    }

    async fn show(
        &mut self,
        peer: PublicKey,
        note: DeviceNote,
        replaces: u32,
        reply_error: Option<String>,
    ) {
        let device = peer.to_string();
        let mut laptop_note = note.on_laptop(&self.device_name(&device).await);
        laptop_note.replaces = replaces;
        laptop_note.reply_error = reply_error;
        laptop_note.picture = self.picture(peer, &note).await;
        let Some(id) = self.server.show(&laptop_note).await else {
            return;
        };
        self.book.record(&device, &note.key, Shown::of(id, &note));
        self.save();
    }

    async fn picture(&mut self, peer: PublicKey, note: &DeviceNote) -> Option<String> {
        let name = IconName {
            app: note.app.clone(),
            hash: note.icon.clone()?,
        };
        let device = peer.to_string();
        if let Some(path) = self.icons.saved(&name, &device) {
            return Some(path);
        }
        if self.asks.ask(&name, &device, &note.key, Instant::now()) {
            let ask = json!({ "app": name.app, "icon": name.hash });
            self.send(peer, NOTIFICATION_ICON_ASK, ask).await;
        }
        None
    }

    async fn icon_sent(&mut self, peer: PublicKey, body: &Value) {
        let Some(name) = IconName::read(body) else {
            return;
        };
        let device = peer.to_string();
        if !self.asks.was_asked(&name, &device) {
            log::debug!("{peer} sent an icon of {} that wasn't asked for", name.app);
            return;
        }
        if !self.icons.save(&name, body, &device) {
            self.asks.refused(&name, &device);
            return;
        }
        for waiting in self.asks.arrived(&name) {
            let Ok(peer) = waiting.device.parse::<PublicKey>() else {
                continue;
            };
            let Some(shown) = self.book.shown(&waiting.device, &waiting.key) else {
                continue;
            };
            let Some(mut note) = shown.note.clone() else {
                continue;
            };
            if note.icon.as_deref() == Some(name.hash.as_str()) {
                note.silent = true;
                let replaces = shown.id;
                self.show(peer, note, replaces, None).await;
            }
        }
    }

    async fn removed(&mut self, peer: PublicKey, body: &Value) {
        let Some(key) = body.get("key").and_then(Value::as_str) else {
            return;
        };
        let shown = self.book.removed_on_device(&peer.to_string(), key);
        self.save();
        if let Some(shown) = shown {
            self.server.close(shown.id).await;
        }
    }

    async fn active(&mut self, peer: PublicKey, body: &Value) {
        let Some(keys) = body.get("keys").and_then(Value::as_array) else {
            return;
        };
        let active: HashSet<String> = keys
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let gone = self.book.keep_only(&peer.to_string(), &active);
        self.save();
        for shown in gone {
            self.server.close(shown.id).await;
        }
    }

    async fn replied_on_device(&mut self, peer: PublicKey, body: &Value) {
        let device = peer.to_string();
        let Some(key) = body.get("key").and_then(Value::as_str) else {
            return;
        };
        self.replies.answered(&device, key);
        let error = body.get("error").and_then(Value::as_str);
        let Some(error) = error else {
            if let Some(shown) = self.book.take(&device, key) {
                self.save();
                self.server.close(shown.id).await;
            }
            return;
        };
        let error: String = error.chars().take(LONGEST_REPLY_ERROR).collect();
        self.reshow_with_error(peer, key, error).await;
    }

    async fn reshow_with_error(&mut self, peer: PublicKey, key: &str, error: String) {
        let Some(shown) = self.book.shown(&peer.to_string(), key) else {
            return;
        };
        let Some(mut note) = shown.note.clone() else {
            log::debug!("a reply error for a notification whose words aren't here any more");
            return;
        };
        note.silent = true;
        let replaces = shown.id;
        self.show(peer, note, replaces, Some(error)).await;
    }

    async fn invoked(&self, id: u32, action: &str) {
        let Some(action) = device_action(action) else {
            return;
        };
        let Some(owner) = self.book.owner_of(id) else {
            return;
        };
        let Ok(peer) = owner.device.parse::<PublicKey>() else {
            return;
        };
        let Some(label) = self
            .book
            .shown(&owner.device, &owner.key)
            .and_then(|shown| shown.actions.iter().find(|known| known.id == action))
            .map(|known| known.label.clone())
        else {
            return;
        };
        let pressed = json!({ "key": owner.key, "action": action, "label": label });
        if !self.send(peer, NOTIFICATION_ACTION, pressed).await {
            log::debug!("{peer} is not linked, so a notification's action went nowhere");
        }
    }

    async fn replied_on_laptop(&mut self, id: u32, text: &str) {
        let Some(owner) = self.book.owner_of(id) else {
            log::debug!("a reply to a notification that isn't a device's");
            return;
        };
        let Ok(peer) = owner.device.parse::<PublicKey>() else {
            return;
        };
        let Some(action) = self
            .book
            .shown(&owner.device, &owner.key)
            .and_then(|shown| shown.reply.clone())
        else {
            self.reshow_with_error(peer, &owner.key, TAKES_NO_REPLY.to_owned())
                .await;
            return;
        };
        let text: String = text.chars().take(LONGEST_REPLY).collect();
        let reply = json!({
            "key": owner.key,
            "action": action.id,
            "label": action.label,
            "text": text,
        });
        if self.send(peer, NOTIFICATION_REPLY, reply).await {
            self.replies.sent(&owner.device, &owner.key);
            return;
        }
        let name = self.device_name(&owner.device).await;
        let error = format!("{name} isn't connected");
        self.reshow_with_error(peer, &owner.key, error).await;
    }

    async fn reply_overdue(&mut self, device: &str, key: &str) {
        let Ok(peer) = device.parse::<PublicKey>() else {
            return;
        };
        let name = self.device_name(device).await;
        let error = format!("{name} didn't answer");
        self.reshow_with_error(peer, key, error).await;
    }

    async fn closed(&mut self, id: u32, reason: u32) {
        let Some((owner, shown)) = self.book.take_by_id(id) else {
            return;
        };
        if reason == DISMISSED_BY_USER {
            self.book.dismissed(&owner.device, &owner.key, &shown);
            if shown.clearable
                && let Ok(peer) = owner.device.parse::<PublicKey>()
            {
                self.send(peer, NOTIFICATION_DISMISS, json!({ "key": owner.key }))
                    .await;
            }
        }
        self.save();
    }

    async fn forget(&mut self, device: &str) {
        self.asks.drop_device(device);
        self.icons.forget(device);
        let gone = self.book.forget(device);
        self.save();
        for shown in gone {
            self.server.close(shown.id).await;
        }
    }

    async fn device_name(&self, device: &str) -> String {
        self.node
            .device(device)
            .await
            .ok()
            .flatten()
            .map_or_else(|| UNNAMED_DEVICE.to_owned(), |view| view.name)
    }

    async fn send(&self, peer: PublicKey, kind: &str, body: Value) -> bool {
        let packet = Packet::new(kind, body);
        self.node
            .send(peer, packet.to_bytes())
            .await
            .unwrap_or(false)
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        if let Err(error) = write_private_json(file, &self.book) {
            log::warn!("{KEPT_FILE} could not be saved: {error}");
        }
    }
}
