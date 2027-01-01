use std::sync::{Arc, Mutex};

use tokio::sync::Notify;
use zbus::fdo;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{SerializeDict, Type};

pub const CODE: &str = "mars-link:1:made-up-pairing-code";
pub const NO_APP: &str = "the app isn't available on this laptop";
const PATH: &str = "/org/mars/Link";

pub type PlaceRow = (String, i32, i32, i32, i32);
pub const CLOSES_AT: u64 = 1_800_000_300;

pub type ScreenRow = (
    u32,
    u32,
    u32,
    f64,
    f64,
    Vec<u32>,
    Vec<(i32, i32, i32, i32)>,
    Vec<(String, i32, i32, i32, i32, String)>,
);

pub type DeviceRow = (String, String, String, String, bool, bool, u64);
pub type PreferencesRow = (bool, bool, String, String);
pub const LINKED_AT: u64 = 1_800_000_000;
pub type SoundRow = (String, String, String, String, String, String);
pub type TogetherRow = (Vec<String>, String);

pub type DisplayRow = (String, bool, String, String);
pub type CameraRow = (String, String, String, String, Vec<String>);
pub type TransferRow = (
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
pub const SENT_ID: u64 = 41;

pub type PointerRow = (
    String,
    String,
    String,
    u32,
    u32,
    u32,
    f64,
    f64,
    Vec<u32>,
    Vec<(i32, i32, i32, i32)>,
    Vec<(String, i32, i32, i32, i32, String)>,
    String,
    String,
);

#[derive(Clone, Default)]
pub struct State {
    pub devices: Vec<DeviceRow>,
    pub preferences: PreferencesRow,
    pub calls: Vec<String>,
    pub open: bool,
    pub waiting: bool,
    pub app: bool,
    pub setup: Option<SetupReport>,
    pub setup_answers_on: Option<Arc<Notify>>,
    pub group: (String, String),
    pub pointers: Vec<PointerRow>,
    pub screens: Vec<(String, ScreenRow)>,
    pub placed: Vec<Vec<PlaceRow>>,
    pub displays: Option<Vec<DisplayRow>>,
    pub refuse_display: Option<String>,
    pub displayed: Vec<(String, bool)>,
    pub bluetooth_pairable: Vec<String>,
    pub bluetooth_asked: Vec<String>,
    pub bluetooth_audio: Option<Vec<String>>,
    pub bluetooth_name: String,
    pub bluetooth_audio_claimed: Vec<String>,
    pub pointer_withheld: Option<Vec<String>>,
    pub cameras: Option<Vec<CameraRow>>,
    pub sound: Vec<SoundRow>,
    pub together: TogetherRow,
    pub transfers: Vec<TransferRow>,
    pub refuse_look: Option<String>,
    pub rings: Vec<(String, bool)>,
}

struct LinkIface {
    state: Arc<Mutex<State>>,
}

impl LinkIface {
    fn called(&self, call: String) {
        self.state.lock().unwrap().calls.push(call);
    }

    async fn change_device(
        &self,
        emitter: &SignalEmitter<'_>,
        device: &str,
        change: impl FnOnce(&mut DeviceRow) + Send,
    ) -> bool {
        let paired = {
            let mut state = self.state.lock().unwrap();
            let row = state.devices.iter_mut().find(|row| row.0 == device);
            row.map(change).is_some()
        };
        if paired {
            Self::devices_changed(emitter).await.unwrap();
        }
        paired
    }
}

#[derive(Clone, Default, SerializeDict, Type)]
#[zvariant(signature = "a{sv}", rename_all = "camelCase")]
pub struct SetupReport {
    pub state: String,
    pub closed: String,
    pub detail: String,
    pub ssid: String,
    pub password: String,
    pub wifi_qr: String,
    pub phones: u32,
    pub sent: u64,
    pub total: u64,
    pub downloads: u32,
    pub closes_at: u64,
}

#[zbus::interface(name = "org.mars.Link1")]
impl LinkIface {
    async fn start_setup(&self) -> fdo::Result<String> {
        let answers_on = {
            let mut state = self.state.lock().unwrap();
            state.calls.push("StartSetup".into());
            if !state.app {
                return Err(fdo::Error::Failed(NO_APP.into()));
            }
            state.setup_answers_on.take()
        };
        if let Some(answers_on) = answers_on {
            answers_on.notified().await;
        }
        self.state.lock().unwrap().open = true;
        Ok(CODE.into())
    }

    fn stop_setup(&self) {
        self.state.lock().unwrap().calls.push("StopSetup".into());
    }

    fn setup(&self) -> SetupReport {
        let reported = self.state.lock().unwrap().setup.clone();
        reported.unwrap_or_else(|| SetupReport {
            state: "off".into(),
            ..SetupReport::default()
        })
    }

    fn group_state(&self) -> (String, String) {
        self.state.lock().unwrap().group.clone()
    }

    #[zbus(signal)]
    async fn group_state_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn setup_changed(emitter: &SignalEmitter<'_>, status: &SetupReport) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn pairing_code_changed(emitter: &SignalEmitter<'_>, code: &str) -> zbus::Result<()>;

    fn devices(&self) -> Vec<DeviceRow> {
        self.state.lock().unwrap().devices.clone()
    }

    fn start_pairing(&self) -> String {
        let mut state = self.state.lock().unwrap();
        state.calls.push("StartPairing".into());
        state.open = true;
        CODE.into()
    }

    async fn answer_pairing(
        &self,
        accept: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> bool {
        let waited = {
            let mut state = self.state.lock().unwrap();
            state.calls.push(format!("AnswerPairing {accept}"));
            let waited = state.waiting;
            state.waiting = false;
            waited
        };
        if waited {
            self.state.lock().unwrap().open = false;
            Self::pairing_ended(&emitter).await.unwrap();
        }
        waited
    }

    fn pairing_closes_at(&self) -> u64 {
        if self.state.lock().unwrap().open {
            CLOSES_AT
        } else {
            0
        }
    }

    async fn cancel_pairing(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        let was_open = {
            let mut state = self.state.lock().unwrap();
            state.calls.push("CancelPairing".into());
            std::mem::take(&mut state.open)
        };
        if was_open {
            Self::pairing_ended(&emitter).await.unwrap();
        }
    }

    async fn forget(
        &self,
        device: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> bool {
        let forgotten = {
            let mut state = self.state.lock().unwrap();
            state.calls.push(format!("Forget {device}"));
            let before = state.devices.len();
            state.devices.retain(|row| row.0 != device);
            state.devices.len() < before
        };
        if forgotten {
            Self::devices_changed(&emitter).await.unwrap();
        }
        forgotten
    }

    async fn set_opens_links(
        &self,
        device: &str,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> bool {
        self.called(format!("SetOpensLinks {device} {on}"));
        self.change_device(&emitter, device, |row| row.4 = on).await
    }

    async fn set_shows_notifications(
        &self,
        device: &str,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> bool {
        self.called(format!("SetShowsNotifications {device} {on}"));
        self.change_device(&emitter, device, |row| row.5 = on).await
    }

    async fn rename(
        &self,
        device: &str,
        name: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> bool {
        self.called(format!("Rename {device} {name}"));
        self.change_device(&emitter, device, |row| row.1 = name.into())
            .await
    }

    fn preferences(&self) -> PreferencesRow {
        self.state.lock().unwrap().preferences.clone()
    }

    fn set_shares_copies(&self, on: bool) {
        self.called(format!("SetSharesCopies {on}"));
        self.state.lock().unwrap().preferences.0 = on;
    }

    fn set_direct_wifi(&self, on: bool) {
        self.called(format!("SetDirectWifi {on}"));
        self.state.lock().unwrap().preferences.1 = on;
    }

    fn set_received_folder(&self, folder: &str) {
        self.called(format!("SetReceivedFolder {folder}|"));
        self.state.lock().unwrap().preferences.2 = folder.into();
    }

    #[zbus(signal)]
    async fn preferences_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    fn ping(&self, device: &str) -> bool {
        let mut state = self.state.lock().unwrap();
        state.calls.push(format!("Ping {device}"));
        state
            .devices
            .iter()
            .any(|row| row.0 == device && !row.2.is_empty())
    }

    async fn ring(
        &self,
        device: &str,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> bool {
        let rung = {
            let mut state = self.state.lock().unwrap();
            state.calls.push(format!("Ring {device} {on}"));
            let row = state.rings.iter_mut().find(|(key, _)| key == device);
            row.map(|(_, ringing)| *ringing = on).is_some()
        };
        if rung {
            Self::rings_changed(&emitter).await.unwrap();
        }
        rung
    }

    fn rings(&self) -> Vec<(String, bool)> {
        self.state.lock().unwrap().rings.clone()
    }

    #[zbus(signal)]
    async fn rings_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    fn look_now(&self) -> fdo::Result<()> {
        let mut state = self.state.lock().unwrap();
        state.calls.push("LookNow".into());
        match state.refuse_look.clone() {
            Some(words) => Err(fdo::Error::Failed(words)),
            None => Ok(()),
        }
    }

    fn transfers(&self) -> Vec<TransferRow> {
        self.state.lock().unwrap().transfers.clone()
    }

    fn send_files(&self, device: &str, paths: Vec<String>) -> u64 {
        let listed = paths
            .into_iter()
            .reduce(|all, path| format!("{all} {path}"))
            .unwrap_or_default();
        self.called(format!("SendFiles {device} {listed}"));
        SENT_ID
    }

    fn send_text(&self, device: &str, text: &str) -> bool {
        self.called(format!("SendText {device} {text}"));
        true
    }

    fn open_url(&self, device: &str, url: &str) -> bool {
        self.called(format!("OpenUrl {device} {url}"));
        true
    }

    fn cancel_transfer(&self, transfer: u64) -> bool {
        self.called(format!("CancelTransfer {transfer}"));
        true
    }

    fn set_speaker(&self, device: &str, on: bool) -> bool {
        self.called(format!("SetSpeaker {device} {on}"));
        true
    }

    fn set_camera_offered(&self, device: &str, on: bool) {
        self.called(format!("SetCameraOffered {device} {on}"));
    }

    fn set_camera_lens(&self, device: &str, lens: &str) {
        self.called(format!("SetCameraLens {device} {lens}"));
    }

    fn cameras(&self) -> fdo::Result<Vec<CameraRow>> {
        self.state
            .lock()
            .unwrap()
            .cameras
            .clone()
            .ok_or_else(|| fdo::Error::UnknownMethod("no Cameras here".into()))
    }

    #[zbus(signal)]
    async fn cameras_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    fn set_microphone_source(&self, device: &str) {
        self.called(format!("SetMicrophoneSource {device}|"));
    }

    async fn set_pointer_sharing(
        &self,
        device: &str,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        {
            let mut state = self.state.lock().unwrap();
            state.calls.push(format!("SetPointerSharing {device} {on}"));
            if let Some(withheld) = state.pointer_withheld.as_mut() {
                withheld.retain(|key| key != device);
                if !on {
                    withheld.push(device.into());
                }
            }
        }
        Self::pointers_changed(&emitter).await.unwrap();
    }

    fn pointer_sharing(&self) -> fdo::Result<Vec<String>> {
        let state = self.state.lock().unwrap();
        let withheld = state
            .pointer_withheld
            .as_ref()
            .ok_or_else(|| fdo::Error::UnknownMethod("no PointerSharing here".into()))?;
        Ok(state
            .pointers
            .iter()
            .map(|row| row.0.clone())
            .filter(|key| !withheld.contains(key))
            .collect())
    }

    #[zbus(signal)]
    async fn transfer_changed(emitter: &SignalEmitter<'_>, row: &TransferRow) -> zbus::Result<()>;

    fn sound(&self) -> Vec<SoundRow> {
        self.state.lock().unwrap().sound.clone()
    }

    fn together(&self) -> TogetherRow {
        self.state.lock().unwrap().together.clone()
    }

    async fn set_together(
        &self,
        sinks: Vec<String>,
        description: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        {
            let mut state = self.state.lock().unwrap();
            state
                .calls
                .push(format!("SetTogether {} {description}", sinks.join(",")));
            state.together = if sinks.len() >= 2 {
                (sinks, description.into())
            } else {
                TogetherRow::default()
            };
        }
        Self::sound_changed(&emitter).await.unwrap();
    }

    #[zbus(signal)]
    async fn sound_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    fn pointers(&self) -> Vec<PointerRow> {
        self.state.lock().unwrap().pointers.clone()
    }

    fn screens(&self) -> Vec<(String, ScreenRow)> {
        self.state.lock().unwrap().screens.clone()
    }

    fn place_pointers(&self, places: Vec<PlaceRow>) {
        self.state.lock().unwrap().placed.push(places);
    }

    fn displays(&self) -> fdo::Result<Vec<DisplayRow>> {
        let state = self.state.lock().unwrap();
        state
            .displays
            .clone()
            .ok_or_else(|| fdo::Error::UnknownMethod("no Displays here".into()))
    }

    fn set_display(&self, device: &str, on: bool) -> fdo::Result<()> {
        let mut state = self.state.lock().unwrap();
        if let Some(words) = state.refuse_display.clone() {
            return Err(fdo::Error::Failed(words));
        }
        state.displayed.push((device.into(), on));
        Ok(())
    }

    fn pair_bluetooth(&self, device: &str) -> bool {
        let mut state = self.state.lock().unwrap();
        if !state.bluetooth_pairable.iter().any(|key| key == device) {
            return false;
        }
        state.bluetooth_asked.push(device.into());
        true
    }

    fn bluetooth_name(&self) -> String {
        self.state.lock().unwrap().bluetooth_name.clone()
    }

    fn bluetooth_audio(&self) -> fdo::Result<Vec<String>> {
        self.state
            .lock()
            .unwrap()
            .bluetooth_audio
            .clone()
            .ok_or_else(|| fdo::Error::UnknownMethod("no BluetoothAudio here".into()))
    }

    async fn set_bluetooth_audio(
        &self,
        device: &str,
        on: bool,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> bool {
        {
            let mut state = self.state.lock().unwrap();
            state.calls.push(format!("SetBluetoothAudio {device} {on}"));
            if !state
                .bluetooth_audio_claimed
                .iter()
                .any(|key| key == device)
            {
                return false;
            }
            let allowed = state.bluetooth_audio.get_or_insert_with(Vec::new);
            allowed.retain(|key| key != device);
            if on {
                allowed.push(device.into());
            }
        }
        Self::pointers_changed(&emitter).await.unwrap();
        true
    }

    #[zbus(signal)]
    async fn displays_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn pointers_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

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
}

pub struct Fake {
    pub conn: zbus::Connection,
    pub state: Arc<Mutex<State>>,
}

#[must_use]
pub fn device(id: &str, name: &str, via: &str) -> DeviceRow {
    (
        id.into(),
        name.into(),
        via.into(),
        "192.0.2.7".into(),
        true,
        true,
        LINKED_AT,
    )
}

impl Fake {
    pub async fn start(address: &str, state: State) -> Fake {
        let state = Arc::new(Mutex::new(state));
        let conn = zbus::connection::Builder::address(address)
            .unwrap()
            .name("org.mars.Link")
            .unwrap()
            .serve_at(
                PATH,
                LinkIface {
                    state: Arc::clone(&state),
                },
            )
            .unwrap()
            .build()
            .await
            .unwrap();
        Fake { conn, state }
    }

    fn emitter(&self) -> SignalEmitter<'_> {
        SignalEmitter::new(&self.conn, PATH).unwrap()
    }

    pub async fn ask_to_pair(&self, name: &str, device: &str, model: &str, screen: &ScreenRow) {
        self.state.lock().unwrap().waiting = true;
        LinkIface::pairing_request(&self.emitter(), name, device, model, screen)
            .await
            .unwrap();
    }

    pub async fn ask_to_pair_as_before(&self, name: &str, device: &str) {
        self.state.lock().unwrap().waiting = true;
        self.conn
            .emit_signal(
                None::<&str>,
                PATH,
                "org.mars.Link1",
                "PairingRequest",
                &(name, device),
            )
            .await
            .unwrap();
    }

    pub async fn report_setup(&self, status: &SetupReport) {
        self.state.lock().unwrap().setup = Some(status.clone());
        LinkIface::setup_changed(&self.emitter(), status)
            .await
            .unwrap();
    }

    pub async fn report_group(&self, state: &str, detail: &str) {
        self.state.lock().unwrap().group = (state.into(), detail.into());
        LinkIface::group_state_changed(&self.emitter())
            .await
            .unwrap();
    }

    pub async fn change_code(&self, code: &str) {
        LinkIface::pairing_code_changed(&self.emitter(), code)
            .await
            .unwrap();
    }

    pub async fn end_pairing(&self) {
        self.state.lock().unwrap().open = false;
        LinkIface::pairing_ended(&self.emitter()).await.unwrap();
    }

    pub async fn change_preferences(&self, row: PreferencesRow) {
        self.state.lock().unwrap().preferences = row;
        LinkIface::preferences_changed(&self.emitter())
            .await
            .unwrap();
    }

    pub async fn set_via(&self, device: &str, via: &str) {
        for row in &mut self.state.lock().unwrap().devices {
            if row.0 == device {
                row.2 = via.into();
            }
        }
        LinkIface::devices_changed(&self.emitter()).await.unwrap();
    }

    pub async fn set_sound(&self, rows: Vec<SoundRow>) {
        self.state.lock().unwrap().sound = rows;
        LinkIface::sound_changed(&self.emitter()).await.unwrap();
    }

    pub async fn set_pointers(&self, pointers: Vec<PointerRow>) {
        self.state.lock().unwrap().pointers = pointers;
        LinkIface::pointers_changed(&self.emitter()).await.unwrap();
    }

    pub async fn set_screens(&self, screens: Vec<(String, ScreenRow)>) {
        self.state.lock().unwrap().screens = screens;
        LinkIface::pointers_changed(&self.emitter()).await.unwrap();
    }

    pub async fn set_cameras(&self, rows: Vec<CameraRow>) {
        self.state.lock().unwrap().cameras = Some(rows);
        LinkIface::cameras_changed(&self.emitter()).await.unwrap();
    }

    pub async fn set_displays(&self, displays: Vec<DisplayRow>) {
        self.state.lock().unwrap().displays = Some(displays);
        LinkIface::displays_changed(&self.emitter()).await.unwrap();
    }

    #[must_use]
    pub fn bluetooth_asked(&self) -> Vec<String> {
        self.state.lock().unwrap().bluetooth_asked.clone()
    }

    #[must_use]
    pub fn displayed(&self) -> Vec<(String, bool)> {
        self.state.lock().unwrap().displayed.clone()
    }

    #[must_use]
    pub fn placed(&self) -> Vec<Vec<PlaceRow>> {
        self.state.lock().unwrap().placed.clone()
    }

    pub async fn report_transfer(&self, row: &TransferRow) {
        LinkIface::transfer_changed(&self.emitter(), row)
            .await
            .unwrap();
    }

    #[must_use]
    pub fn calls(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.clone()
    }
}
