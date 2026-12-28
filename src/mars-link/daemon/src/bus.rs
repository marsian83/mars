use mars_link_core::LinkKind;
use mars_link_core::NodeHandle;
use mars_link_core::Notice;
use mars_link_core::Notices;
use mars_link_core::Stopped;
use mars_link_proto::PublicKey;
use mars_link_proto::cleaned_name;
use serde::Serialize;
use std::time::Duration;
use std::time::SystemTime;

use tokio::sync::watch;
use tokio::time;
use zbus::Connection;
use zbus::fdo;
use zbus::interface;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::Type;

use crate::bluetooth::BluetoothRoute;
use crate::cameras::CameraRow;
use crate::cameras::Cameras;
use crate::clipboard::text_packet;
use crate::device_info;
use crate::device_info::DeviceInfoRow;
use crate::devices::Devices;
use crate::displays::DisplayRow;
use crate::displays::Displays;
use crate::faces::FaceRow;
use crate::features::Features;
use crate::files::FileTransfers;
use crate::files::TransferRow;
use crate::group_state::GroupStatus;
use crate::open_url::url_packet;
use crate::packet::PING;
use crate::packet::Packet;
use crate::packet::RING;
use crate::packet::TEXT;
use crate::packet::URL_OPEN;
use crate::pairing_request::Asker;
use crate::pointers::PlaceRow;
use crate::pointers::PointerRow;
use crate::pointers::Pointers;
use crate::pointers::ScreenEntry;
use crate::pointers::ScreenRow;
use crate::preferences::Preferences;
use crate::preferences::PreferencesRow;
use crate::reach::Reach;
use crate::rings::Rings;
use crate::setup::Setup;
use crate::setup::SetupStatus;
use crate::sound::Sound;
use crate::sound::SoundRow;
use crate::sound::TogetherRow;

pub(crate) const BUS_NAME: &str = "org.mars.Link";
pub(crate) const OBJECT_PATH: &str = "/org/mars/Link";
const CANT_OPEN_LINKS: &str = "has an app that can't open links yet";
const NOT_PAIRED: &str = "isn't a paired device";
const CANT_TAKE_TEXT: &str = "has an app that can't take text yet";
const CANT_RING: &str = "has an app that can't ring yet";
const SETUP_SIGNAL_GAP: Duration = Duration::from_millis(250);

const NEVER_LINKED: u64 = 0;

#[derive(Serialize, Type)]
struct DeviceRow {
    key: String,
    name: String,
    link: String,
    address: String,
    opens_links: bool,
    shows_notifications: bool,
    last_linked: u64,
}

pub(crate) struct LinkService {
    pub(crate) node: NodeHandle,
    pub(crate) reach: Reach,
    pub(crate) setup: Setup,
    pub(crate) pointers: Pointers,
    pub(crate) files: FileTransfers,
    pub(crate) displays: Displays,
    pub(crate) sound: Sound,
    pub(crate) cameras: Cameras,
    pub(crate) devices: Devices,
    pub(crate) preferences: Preferences,
    pub(crate) rings: Rings,
}

#[interface(name = "org.mars.Link1")]
impl LinkService {
    async fn devices(&self) -> fdo::Result<Vec<DeviceRow>> {
        let devices = self.node.devices().await.map_err(stopping)?;
        Ok(devices
            .into_iter()
            .map(|device| DeviceRow {
                link: device.link.map_or("", LinkKind::as_str).to_owned(),
                opens_links: self.devices.opens_links(&device.key),
                shows_notifications: self.devices.shows_notifications(&device.key),
                last_linked: self
                    .devices
                    .last_linked(&device.key)
                    .unwrap_or(NEVER_LINKED),
                key: device.key,
                name: device.name,
                address: device.address,
            })
            .collect())
    }

    async fn start_pairing(&self) -> fdo::Result<String> {
        self.reach.open_for_pairing();
        let code = self
            .node
            .start_pairing()
            .await
            .map_err(stopping)?
            .map_err(|reason| fdo::Error::Failed(reason.to_string()))?;
        self.setup.pairing_opened(code.clone());
        Ok(code)
    }

    async fn start_setup(&self) -> fdo::Result<String> {
        self.setup
            .start()
            .await
            .map_err(|reason| fdo::Error::Failed(reason.to_string()))
    }

    fn stop_setup(&self) {
        self.setup.stop();
    }

    fn setup(&self) -> SetupStatus {
        self.setup.status()
    }

    fn group_state(&self) -> GroupStatus {
        self.reach.group_state().status()
    }

    async fn answer_pairing(&self, accept: bool) -> fdo::Result<bool> {
        self.node.answer_pairing(accept).await.map_err(stopping)
    }

    async fn cancel_pairing(&self) -> fdo::Result<()> {
        self.node.cancel_pairing().await.map_err(stopping)
    }

    async fn pairing_closes_at(&self) -> fdo::Result<u64> {
        let closes_at = self.node.pairing_closes_at().await.map_err(stopping)?;
        Ok(closes_at
            .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_secs()))
    }

    async fn look_now(&self) -> fdo::Result<()> {
        self.node.look_now().await.map_err(stopping)?;
        self.reach.look_now().await;
        Ok(())
    }

    async fn forget(&self, device: &str) -> fdo::Result<bool> {
        let key = device_key(device)?;
        self.devices.forget(device);
        self.node.forget(key).await.map_err(stopping)
    }

    async fn set_opens_links(
        &self,
        device: &str,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<bool> {
        device_key(device)?;
        let paired = self.node.device(device).await.map_err(stopping)?.is_some();
        if paired {
            self.devices.set_opens_links(device, on);
            LinkService::devices_changed(&emitter).await?;
        }
        Ok(paired)
    }

    async fn set_shows_notifications(
        &self,
        device: &str,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<bool> {
        device_key(device)?;
        let paired = self.node.device(device).await.map_err(stopping)?.is_some();
        if paired {
            self.devices.set_shows_notifications(device, on);
            LinkService::devices_changed(&emitter).await?;
        }
        Ok(paired)
    }

    async fn rename(&self, device: &str, name: &str) -> fdo::Result<bool> {
        let key = device_key(device)?;
        self.node
            .rename(key, cleaned_name(name))
            .await
            .map_err(stopping)
    }

    fn preferences(&self) -> PreferencesRow {
        self.preferences.row()
    }

    async fn set_shares_copies(
        &self,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        self.preferences.set_shares_copies(on);
        Ok(LinkService::preferences_changed(&emitter).await?)
    }

    async fn set_direct_wifi(
        &self,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        self.preferences.set_direct_wifi(on);
        self.reach.direct_wifi_switched();
        Ok(LinkService::preferences_changed(&emitter).await?)
    }

    async fn set_received_folder(
        &self,
        folder: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        self.preferences
            .set_received_folder(folder)
            .map_err(|refused| fdo::Error::Failed(refused.to_string()))?;
        Ok(LinkService::preferences_changed(&emitter).await?)
    }

    #[zbus(signal)]
    async fn preferences_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    fn pair_bluetooth(&self, device: &str) -> fdo::Result<bool> {
        let key = device_key(device)?;
        Ok(self
            .pointers
            .bluetooth()
            .is_some_and(|bluetooth| bluetooth.ask_to_pair(key)))
    }

    fn bluetooth_name(&self) -> String {
        self.pointers
            .bluetooth()
            .and_then(BluetoothRoute::alias)
            .unwrap_or_default()
    }

    fn bluetooth_audio(&self) -> Vec<String> {
        self.pointers
            .bluetooth()
            .map(|bluetooth| bluetooth.sound().into_iter().collect())
            .unwrap_or_default()
    }

    async fn set_bluetooth_audio(
        &self,
        device: &str,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<bool> {
        device_key(device)?;
        let done = self
            .pointers
            .bluetooth()
            .is_some_and(|bluetooth| bluetooth.allow_sound(device, on));
        if done {
            LinkService::pointers_changed(&emitter).await?;
        }
        Ok(done)
    }

    async fn pointers(&self) -> fdo::Result<Vec<PointerRow>> {
        self.pointers.rows(&self.node).await.map_err(stopping)
    }

    async fn faces(&self) -> fdo::Result<Vec<FaceRow>> {
        Ok(self.devices.faces(&self.paired().await?))
    }

    async fn screens(&self) -> fdo::Result<Vec<ScreenEntry>> {
        Ok(self.pointers.screens(&self.paired().await?))
    }

    #[zbus(signal)]
    pub(crate) async fn faces_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    async fn device_info(&self) -> fdo::Result<Vec<DeviceInfoRow>> {
        Ok(self.devices.info(&self.paired().await?))
    }

    async fn ask_device_info(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        device_info::ask(&self.node, &self.devices, emitter.into_owned())
            .await
            .map_err(stopping)
    }

    #[zbus(signal)]
    pub(crate) async fn device_info_changed(
        emitter: &SignalEmitter<'_>,
        device: &str,
    ) -> zbus::Result<()>;

    fn place_pointers(&self, places: Vec<PlaceRow>) {
        self.pointers.place(places);
        self.displays.placed();
    }

    async fn set_display(&self, device: &str, on: bool) -> fdo::Result<()> {
        device_key(device)?;
        self.displays
            .set(device, on)
            .await
            .map_err(fdo::Error::Failed)
    }

    fn displays(&self) -> Vec<DisplayRow> {
        self.displays.rows()
    }

    #[zbus(signal)]
    pub(crate) async fn displays_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    fn sound(&self) -> Vec<SoundRow> {
        self.sound.rows()
    }

    fn together(&self) -> TogetherRow {
        self.sound.together()
    }

    async fn set_together(&self, sinks: Vec<String>, description: String) -> fdo::Result<()> {
        self.sound
            .set_together(sinks, description)
            .await
            .map_err(fdo::Error::Failed)
    }

    fn microphone_source(&self) -> String {
        self.sound.microphone_source()
    }

    async fn set_microphone_source(&self, source: String) -> fdo::Result<()> {
        self.sound
            .set_microphone_source(source)
            .await
            .map_err(fdo::Error::Failed)
    }

    async fn set_speaker(&self, device: String, on: bool) -> fdo::Result<bool> {
        self.sound
            .set_speaker(device, on)
            .await
            .map(|()| true)
            .map_err(fdo::Error::Failed)
    }

    #[zbus(signal)]
    pub(crate) async fn sound_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    fn cameras(&self) -> Vec<CameraRow> {
        self.cameras.rows()
    }

    async fn set_camera_lens(&self, device: String, lens: String) -> fdo::Result<()> {
        self.paired_device(&device).await?;
        self.cameras
            .set_lens(device, lens)
            .await
            .map_err(fdo::Error::Failed)
    }

    async fn set_camera_offered(&self, device: String, on: bool) -> fdo::Result<()> {
        self.paired_device(&device).await?;
        self.cameras
            .set_offered(device, on)
            .await
            .map_err(fdo::Error::Failed)
    }

    #[zbus(signal)]
    pub(crate) async fn cameras_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    fn pointer_on(&self) -> String {
        self.pointers.holder().unwrap_or_default()
    }

    async fn pointer_sharing(&self) -> fdo::Result<Vec<String>> {
        Ok(self.pointers.shared_with(self.paired().await?))
    }

    async fn set_pointer_sharing(
        &self,
        device: &str,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        device_key(device)?;
        self.pointers.set_sharing(device, on);
        LinkService::pointers_changed(&emitter).await?;
        Ok(())
    }

    async fn ping(&self, device: &str) -> fdo::Result<bool> {
        let packet = Packet::new(PING, serde_json::json!({}));
        self.node
            .send(device_key(device)?, packet.to_bytes())
            .await
            .map_err(stopping)
    }

    async fn ring(&self, device: &str, on: bool) -> fdo::Result<bool> {
        let packet = Packet::new(RING, serde_json::json!({ "ring": on })).to_bytes();
        self.refuse_unable(device, RING, CANT_RING).await?;
        self.send_to_linked(device, packet).await
    }

    async fn rings(&self) -> fdo::Result<Vec<(String, bool)>> {
        let devices = self.node.devices().await.map_err(stopping)?;
        Ok(devices
            .into_iter()
            .filter(|device| device.is_linked() && self.devices.supports(&device.key, RING))
            .map(|device| {
                let ringing = self.rings.is_ringing(&device.key);
                (device.key, ringing)
            })
            .collect())
    }

    #[zbus(signal)]
    pub(crate) async fn rings_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    async fn send_text(&self, device: &str, text: &str) -> fdo::Result<bool> {
        let packet = text_packet(text).map_err(fdo::Error::Failed)?;
        self.refuse_unable(device, TEXT, CANT_TAKE_TEXT).await?;
        self.send_to_linked(device, packet).await
    }

    async fn open_url(&self, device: &str, url: &str) -> fdo::Result<bool> {
        let packet = url_packet(url).map_err(fdo::Error::Failed)?;
        self.refuse_unable(device, URL_OPEN, CANT_OPEN_LINKS)
            .await?;
        self.send_to_linked(device, packet).await
    }

    async fn send_files(&self, device: &str, paths: Vec<String>) -> fdo::Result<u64> {
        self.files
            .send(device, paths)
            .await
            .map(|transfer| transfer.0)
            .map_err(|refused| fdo::Error::Failed(refused.to_string()))
    }

    fn cancel_transfer(&self, transfer: u64) -> bool {
        self.files.cancel(transfer)
    }

    fn transfers(&self) -> Vec<TransferRow> {
        self.files.rows()
    }

    #[zbus(signal)]
    pub(crate) async fn transfer_changed(
        emitter: &SignalEmitter<'_>,
        transfer: &TransferRow,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn devices_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn pairing_request(
        emitter: &SignalEmitter<'_>,
        name: &str,
        device: &str,
        model: &str,
        screen: &ScreenRow,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn pairing_ended(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn pairing_code_changed(emitter: &SignalEmitter<'_>, code: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn group_state_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn setup_changed(emitter: &SignalEmitter<'_>, status: &SetupStatus) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn pointers_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn pointer_moved(
        emitter: &SignalEmitter<'_>,
        device: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    pub(crate) async fn pinged(emitter: &SignalEmitter<'_>, device: &str) -> zbus::Result<()>;
}

pub(crate) async fn signal_notices(
    bus: Connection,
    mut notices: Notices,
    features: Features,
    reach: Reach,
    setup: Setup,
) {
    let emitter = SignalEmitter::new(&bus, OBJECT_PATH).expect("the object path is valid");
    while let Some(notice) = notices.recv().await {
        let sent = match notice {
            Notice::DevicesChanged => {
                features.sync_devices(&emitter).await;
                reach.devices_changed();
                features.devices_changed();
                setup.devices_changed().await;
                LinkService::pointers_changed(&emitter).await.ok();
                LinkService::devices_changed(&emitter).await
            }
            Notice::LinkReplaced(_) => Ok(()),
            Notice::PairingRequest {
                name,
                device,
                description,
            } => {
                let asker = Asker::described(&description);
                let key = device.to_string();
                features.described(&key, &asker);
                LinkService::pairing_request(&emitter, &name, &key, &asker.model, &asker.screen)
                    .await
            }
            Notice::PairingEnded => {
                reach.pairing_ended();
                match setup.pairing_ended().await {
                    Some(code) => LinkService::pairing_code_changed(&emitter, &code).await,
                    None => LinkService::pairing_ended(&emitter).await,
                }
            }
            Notice::PairingCodeChanged { code } => {
                setup.pairing_opened(code.clone());
                LinkService::pairing_code_changed(&emitter, &code).await
            }
            Notice::Message { peer, message } => {
                features.on_message(&emitter, peer, &message).await
            }
        };
        if let Err(error) = sent {
            log::debug!("a D-Bus signal was not sent: {error}");
        }
    }
}

pub(crate) async fn signal_group(bus: Connection, mut changes: watch::Receiver<GroupStatus>) {
    let emitter = SignalEmitter::new(&bus, OBJECT_PATH).expect("the object path is valid");
    while changes.changed().await.is_ok() {
        changes.borrow_and_update();
        if let Err(error) = LinkService::group_state_changed(&emitter).await {
            log::debug!("a D-Bus signal was not sent: {error}");
        }
    }
}

pub(crate) async fn signal_setup(bus: Connection, mut changes: watch::Receiver<SetupStatus>) {
    let emitter = SignalEmitter::new(&bus, OBJECT_PATH).expect("the object path is valid");
    while changes.changed().await.is_ok() {
        let status = changes.borrow_and_update().clone();
        if let Err(error) = LinkService::setup_changed(&emitter, &status).await {
            log::debug!("a D-Bus signal was not sent: {error}");
        }
        time::sleep(SETUP_SIGNAL_GAP).await;
    }
}

impl LinkService {
    async fn paired(&self) -> fdo::Result<Vec<String>> {
        let devices = self.node.devices().await.map_err(stopping)?;
        Ok(devices.into_iter().map(|device| device.key).collect())
    }

    async fn paired_device(&self, device: &str) -> fdo::Result<()> {
        device_key(device)?;
        if self.paired().await?.iter().any(|key| key == device) {
            return Ok(());
        }
        Err(fdo::Error::Failed(format!("{device} {NOT_PAIRED}")))
    }

    async fn refuse_unable(&self, device: &str, kind: &str, unable: &str) -> fdo::Result<()> {
        let linked = self
            .node
            .device(device)
            .await
            .map_err(stopping)?
            .is_some_and(|view| view.is_linked());
        if linked && !self.devices.supports(device, kind) {
            return Err(fdo::Error::Failed(format!("{device} {unable}")));
        }
        Ok(())
    }

    async fn send_to_linked(&self, device: &str, packet: Vec<u8>) -> fdo::Result<bool> {
        let sent = self
            .node
            .send(device_key(device)?, packet)
            .await
            .map_err(stopping)?;
        if !sent {
            return Err(fdo::Error::Failed(format!("{device} isn't linked")));
        }
        Ok(true)
    }
}

fn device_key(device: &str) -> fdo::Result<PublicKey> {
    device
        .parse()
        .map_err(|_| fdo::Error::InvalidArgs(format!("not a device key: {device}")))
}

fn stopping(_: Stopped) -> fdo::Error {
    fdo::Error::Failed("mars-link is stopping".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_keep_the_tuple_signatures_clients_read() {
        let device_row = <(String, String, String, String, bool, bool, u64)>::SIGNATURE;
        assert_eq!(DeviceRow::SIGNATURE, device_row);
        assert_eq!(crate::send_command::DeviceRow::SIGNATURE, device_row);
        assert_eq!(FaceRow::SIGNATURE, <(String, Vec<String>)>::SIGNATURE);
        assert_eq!(
            DisplayRow::SIGNATURE,
            <(String, bool, String, String)>::SIGNATURE
        );
        assert_eq!(
            <CameraRow>::SIGNATURE,
            <(String, String, String, String, Vec<String>)>::SIGNATURE
        );
    }
}
