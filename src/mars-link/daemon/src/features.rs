use mars_link_core::NodeHandle;
use mars_link_proto::PublicKey;
use serde_json::Value;
use serde_json::json;
use tokio::sync::mpsc;
use zbus::object_server::SignalEmitter;

use crate::app_log;
use crate::bus::LinkService;
use crate::cable::Plug;
use crate::calls::Calls;
use crate::cameras::Cameras;
use crate::clipboard::Clipboard;
use crate::desktop_notice;
use crate::desktop_notice::Note;
use crate::desktop_notice::Notifier;
use crate::devices::Devices;
use crate::devices::device_name;
use crate::displays::Displays;
use crate::files::FileTransfers;
use crate::media::Media;
use crate::notifications::Notifications;
use crate::open_url;
use crate::packet::CABLE_PLUGGED;
use crate::packet::CAPABILITIES;
use crate::packet::CLIPBOARD;
use crate::packet::CLIPBOARD_CONNECT;
use crate::packet::DEBUG_LOG;
use crate::packet::DEVICE_INFO;
use crate::packet::DISPLAY;
use crate::packet::FACE;
use crate::packet::MARKER_SHOW;
use crate::packet::MPRIS_REQUEST;
use crate::packet::PING;
use crate::packet::Packet;
use crate::packet::RECEIVED;
use crate::packet::RING_STATE;
use crate::packet::SENT;
use crate::packet::UPDATE_CHECK;
use crate::packet::UPDATE_LATEST;
use crate::packet::URL_OPEN;
use crate::pairing_request::Asker;
use crate::phone_book::PhoneBook;
use crate::pointers::Pointers;
use crate::reach::Reach;
use crate::rings::Rings;
use crate::sound::Sound;

const PING_TEXT: &str = "Ping";
const APP_VERSION: &str = "appVersion";

pub(crate) struct FeatureParts {
    pub(crate) node: NodeHandle,
    pub(crate) plugged: mpsc::Sender<Plug>,
    pub(crate) media: Media,
    pub(crate) clipboard: Option<Clipboard>,
    pub(crate) pointers: Pointers,
    pub(crate) files: FileTransfers,
    pub(crate) displays: Displays,
    pub(crate) sound: Sound,
    pub(crate) cameras: Cameras,
    pub(crate) devices: Devices,
    pub(crate) notifier: Notifier,
    pub(crate) notifications: Notifications,
    pub(crate) calls: Calls,
    pub(crate) phone_book: PhoneBook,
    pub(crate) reach: Reach,
    pub(crate) rings: Rings,
}

pub(crate) struct Features {
    node: NodeHandle,
    plugged: mpsc::Sender<Plug>,
    media: Media,
    clipboard: Option<Clipboard>,
    pointers: Pointers,
    files: FileTransfers,
    displays: Displays,
    sound: Sound,
    cameras: Cameras,
    devices: Devices,
    notifier: Notifier,
    notifications: Notifications,
    calls: Calls,
    phone_book: PhoneBook,
    reach: Reach,
    rings: Rings,
}

impl Features {
    pub(crate) fn new(parts: FeatureParts) -> Self {
        Self {
            node: parts.node,
            plugged: parts.plugged,
            media: parts.media,
            clipboard: parts.clipboard,
            pointers: parts.pointers,
            files: parts.files,
            displays: parts.displays,
            sound: parts.sound,
            cameras: parts.cameras,
            devices: parts.devices,
            notifier: parts.notifier,
            notifications: parts.notifications,
            calls: parts.calls,
            phone_book: parts.phone_book,
            reach: parts.reach,
            rings: parts.rings,
        }
    }

    pub(crate) fn devices_changed(&self) {
        self.displays.devices_changed();
        self.sound.devices_changed();
        self.cameras.devices_changed();
    }

    pub(crate) async fn on_message(
        &self,
        emitter: &SignalEmitter<'_>,
        peer: PublicKey,
        message: &[u8],
    ) -> zbus::Result<()> {
        if self.files.on_message(peer, message)
            || self.sound.on_record(peer, message)
            || self.cameras.on_record(peer, message)
        {
            return Ok(());
        }
        let Ok(packet) = serde_json::from_slice::<Packet>(message) else {
            log::debug!("{peer} sent something that is not a packet");
            return Ok(());
        };
        if self.devices.heard_after_silence(&peer.to_string()) {
            LinkService::device_info_changed(emitter, &peer.to_string()).await?;
        }
        match packet.kind.as_str() {
            CAPABILITIES => self.linked(emitter, peer, &packet.body).await?,
            PING => {
                tokio::spawn(show_ping(self.notifier.clone(), self.node.clone(), peer));
                LinkService::pinged(emitter, &peer.to_string()).await?;
            }
            RING_STATE => self.ring_told(emitter, peer, &packet.body).await?,
            CABLE_PLUGGED => {
                self.plugged.try_send(Plug::told(&packet.body)).ok();
            }
            MPRIS_REQUEST => self.media.request(peer, packet.body),
            UPDATE_CHECK => self.check_update(peer, &packet.body),
            FACE => self.face_told(emitter, peer, &packet.body).await?,
            DEVICE_INFO => self.info_told(emitter, peer, &packet.body).await?,
            CLIPBOARD | CLIPBOARD_CONNECT => {
                if let Some(clipboard) = &self.clipboard {
                    clipboard.on_packet(peer, &packet);
                }
            }
            URL_OPEN => self.link_sent(peer, &packet.body),
            DEBUG_LOG => app_log::write(peer, &packet.body),
            MARKER_SHOW => self.reach.show_marker(),
            DISPLAY => {
                self.display_told(emitter, peer, packet.body).await?;
            }
            kind if self.displays.on_packet(peer, kind, &packet.body) => {}
            kind if self.sound.on_packet(peer, kind, &packet.body) => {}
            kind if self.cameras.on_packet(peer, kind, &packet.body) => {}
            kind if Notifications::handles(kind) => {
                self.notifications.on_packet(peer, kind, packet.body);
            }
            kind if PhoneBook::handles(kind) => {
                self.phone_book.on_packet(peer, kind, packet.body);
            }
            kind if Calls::handles(kind) => {
                self.calls.on_packet(peer, kind, packet.body);
            }
            kind if self.pointers.bluetooth().is_some_and(|bluetooth| {
                bluetooth.on_packet(&peer.to_string(), kind, &packet.body)
            }) => {}
            other => log::debug!("{peer} sent {other}, which nothing here handles"),
        }
        Ok(())
    }

    pub(crate) async fn sync_devices(&self, emitter: &SignalEmitter<'_>) {
        let Ok(views) = self.node.devices().await else {
            return;
        };
        let synced = self.devices.sync(&views);
        self.rings.keep_linked(&views);
        self.calls.devices_changed();
        self.phone_book.devices_changed(&views);
        for key in &synced.info_changed {
            LinkService::device_info_changed(emitter, key).await.ok();
        }
        if !synced.forgotten.is_empty() {
            LinkService::faces_changed(emitter).await.ok();
        }
    }

    pub(crate) fn described(&self, device: &str, asker: &Asker) {
        self.devices.described(device, asker);
    }

    async fn display_told(
        &self,
        emitter: &SignalEmitter<'_>,
        peer: PublicKey,
        body: Value,
    ) -> zbus::Result<()> {
        let device = peer.to_string();
        let Some(told) = self.devices.display_told(&device, body) else {
            return Ok(());
        };
        self.pointers.display_told(&device, told.display);
        if told.changed {
            self.displays.screen_told(peer);
            LinkService::pointers_changed(emitter).await?;
        }
        Ok(())
    }

    async fn linked(
        &self,
        emitter: &SignalEmitter<'_>,
        peer: PublicKey,
        capabilities_told: &Value,
    ) -> zbus::Result<()> {
        let device = peer.to_string();
        let unable_changed = self.devices.capabilities_told(&device, capabilities_told);
        self.rings.stopped(&device);
        self.send(peer, &capabilities()).await;
        if let Some(clipboard) = &self.clipboard {
            clipboard.on_linked(peer);
        }
        let version = capabilities_told.get(APP_VERSION).and_then(Value::as_u64);
        self.files.offer_app_update(peer, version);
        if let Some(bluetooth) = self.pointers.bluetooth() {
            bluetooth.on_linked(peer);
        }
        self.notifications.on_linked(peer);
        self.phone_book.on_linked(peer);
        self.displays.capabilities_told();
        self.sound.capabilities_told();
        if unable_changed {
            LinkService::device_info_changed(emitter, &device).await?;
        }
        LinkService::rings_changed(emitter).await?;
        Ok(())
    }

    fn check_update(&self, peer: PublicKey, body: &Value) {
        let version = body.get(APP_VERSION).and_then(Value::as_u64);
        let files = self.files.clone();
        let node = self.node.clone();
        tokio::spawn(async move {
            let latest = match files.check_app_update(peer, version).await {
                Some(build) => json!({
                    "versionCode": build.version_code,
                    "versionName": build.version_name,
                }),
                None => json!({}),
            };
            let packet = Packet::new(UPDATE_LATEST, latest);
            if node.send(peer, packet.to_bytes()).await.is_err() {
                log::debug!("{UPDATE_LATEST} was not sent: mars-link is stopping");
            }
        });
    }

    async fn info_told(
        &self,
        emitter: &SignalEmitter<'_>,
        peer: PublicKey,
        body: &Value,
    ) -> zbus::Result<()> {
        let device = peer.to_string();
        if self.devices.info_told(&device, body) {
            LinkService::device_info_changed(emitter, &device).await?;
        }
        Ok(())
    }

    async fn ring_told(
        &self,
        emitter: &SignalEmitter<'_>,
        peer: PublicKey,
        body: &Value,
    ) -> zbus::Result<()> {
        if self.rings.told(&peer.to_string(), body) {
            LinkService::rings_changed(emitter).await?;
        }
        Ok(())
    }

    async fn face_told(
        &self,
        emitter: &SignalEmitter<'_>,
        peer: PublicKey,
        body: &Value,
    ) -> zbus::Result<()> {
        if self.devices.face_told(&peer.to_string(), body) {
            LinkService::faces_changed(emitter).await?;
        }
        Ok(())
    }

    fn link_sent(&self, peer: PublicKey, body: &Value) {
        let Some(url) = open_url::sent_url(peer, body) else {
            return;
        };
        if self.devices.opens_links(&peer.to_string()) {
            desktop_notice::open(url.into());
            return;
        }
        tokio::spawn(offer_link(
            self.notifier.clone(),
            self.node.clone(),
            peer,
            url,
        ));
    }

    async fn send(&self, peer: PublicKey, packet: &Packet) {
        if self.node.send(peer, packet.to_bytes()).await.is_err() {
            log::debug!("{} was not sent: mars-link is stopping", packet.kind);
        }
    }
}

fn capabilities() -> Packet {
    Packet::new(
        CAPABILITIES,
        json!({ "incomingCapabilities": RECEIVED, "outgoingCapabilities": SENT }),
    )
}

async fn show_ping(notifier: Notifier, node: NodeHandle, peer: PublicKey) {
    let name = device_name(&node, peer).await;
    notifier.show(Note::plain(&name, PING_TEXT)).await;
}

async fn offer_link(notifier: Notifier, node: NodeHandle, peer: PublicKey, url: String) {
    let name = device_name(&node, peer).await;
    let summary = format!("{name} sent a link");
    let note = Note {
        opens: Some(url.clone().into()),
        ..Note::plain(&summary, &url)
    };
    if notifier.show(note).await.is_none() {
        log::info!("a link from {name} wasn't offered: no notification was shown");
    }
}
