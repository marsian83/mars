#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{self};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::user_manager::FakeUserManager;
use common::{Bus, BusKind, Core, LONG_WAIT, eventually, snap};
use mars_core_proto::client::{CallError, Client};
use mars_core_proto::{Role, ToCore};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use zbus::Connection;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

const STATION_PATH: &str = "/net/connman/iwd/0/3";
const HOME_PATH: &str = "/net/connman/iwd/0/3/486f6d65_psk";
const CAFE_PATH: &str = "/net/connman/iwd/0/3/43616665_open";
const ATTIC_PATH: &str = "/net/connman/iwd/0/3/4174746963_psk";
const LOFT_PATH: &str = "/net/connman/iwd/0/3/4c6f6674_psk";
const SHED_PATH: &str = "/net/connman/iwd/0/3/53686564_psk";
const SCAN_TAKES: Duration = Duration::from_millis(150);
const KNOWN_HOME_PATH: &str = "/net/connman/iwd/486f6d65_psk";
const KNOWN_LOFT_PATH: &str = "/net/connman/iwd/4c6f6674_psk";
const WIFI_AGENT: &str = "/com/marslinux/shell/wifi_agent";
const BT_AGENT: &str = "/com/marslinux/shell/bluetooth_agent";
const SIGNAL_AGENT: &str = "/com/marslinux/shell/bar_signal";
const SIGNAL_AGENT_OWNER: &str = "signal agent at ";
const HEADSET_PATH: &str = "/org/bluez/hci0/dev_AA";
const MOUSE_PATH: &str = "/org/bluez/hci0/dev_BB";
const SPEAKER_PATH: &str = "/org/bluez/hci0/dev_CC";
const DEVICES_ON_A_FULL_ADAPTER: usize = 40;
const RIGHT_PASSWORD: &str = "right";
const LOG_POLL: Duration = Duration::from_millis(20);
const ONLY_GETTERS: [&str; 2] = ["GetOrderedNetworks", "GetDiagnostics"];

type Log = Arc<Mutex<Vec<String>>>;

fn logged(log: &Log, line: String) {
    log.lock().unwrap().push(line);
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "net.connman.iwd")]
enum IwdError {
    InProgress(String),
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
    Aborted(String),
    NotFound(String),
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum BluezError {
    #[zbus(error)]
    ZBus(zbus::Error),
    AuthenticationCanceled(String),
}

struct AgentManager(Log);
#[zbus::interface(name = "net.connman.iwd.AgentManager")]
impl AgentManager {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its arguments owned"
    )]
    fn register_agent(&self, agent: ObjectPath<'_>) {
        self.0
            .lock()
            .unwrap()
            .push(format!("RegisterAgent {agent}"));
    }
}

struct IwdAdapter;
#[zbus::interface(name = "net.connman.iwd.Adapter")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl IwdAdapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        true
    }
}

struct IwdDevice(Log);
#[zbus::interface(name = "net.connman.iwd.Device")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl IwdDevice {
    #[zbus(property)]
    fn name(&self) -> String {
        "wlan0".into()
    }
    #[zbus(property)]
    fn powered(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn set_powered(&mut self, powered: bool) {
        self.0
            .lock()
            .unwrap()
            .push(format!("Set Powered {powered}"));
    }
    #[zbus(property)]
    fn mode(&self) -> String {
        "station".into()
    }
    #[zbus(property)]
    fn adapter(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from("/net/connman/iwd/0").unwrap()
    }
}

struct Station {
    log: Log,
    state: String,
    connected: String,
    scanning: bool,
    unheard: Option<Network>,
}
#[zbus::interface(name = "net.connman.iwd.Station")]
impl Station {
    #[zbus(property)]
    fn state(&self) -> String {
        self.state.clone()
    }
    #[zbus(property)]
    fn scanning(&self) -> bool {
        self.scanning
    }
    #[zbus(property)]
    fn connected_network(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(self.connected.as_str()).unwrap()
    }
    fn get_ordered_networks(&self) -> Vec<(OwnedObjectPath, i16)> {
        self.log.lock().unwrap().push("GetOrderedNetworks".into());
        vec![
            (OwnedObjectPath::try_from(HOME_PATH).unwrap(), -5200),
            (OwnedObjectPath::try_from(CAFE_PATH).unwrap(), -7800),
        ]
    }
    async fn scan(
        &mut self,
        #[zbus(connection)] conn: &Connection,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> Result<(), IwdError> {
        logged(&self.log, "Scan".into());
        if self.scanning {
            return Err(IwdError::InProgress("already scanning".into()));
        }
        self.scanning = true;
        self.scanning_changed(&emitter).await.unwrap();
        let heard = self.unheard.take();
        let conn = conn.clone();
        tokio::spawn(async move {
            tokio::time::sleep(SCAN_TAKES).await;
            let server = conn.object_server();
            if let Some(network) = heard {
                server.at(network.path, network).await.unwrap();
            }
            let station = server.interface::<_, Station>(STATION_PATH).await.unwrap();
            let mut scanned = station.get_mut().await;
            scanned.scanning = false;
            scanned
                .scanning_changed(station.signal_emitter())
                .await
                .unwrap();
        });
        Ok(())
    }
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its arguments owned"
    )]
    fn register_signal_level_agent(
        &self,
        agent: ObjectPath<'_>,
        levels: Vec<i16>,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) {
        let mut log = self.log.lock().unwrap();
        log.push(format!("RegisterSignalLevelAgent {agent} {levels:?}"));
        let sender = header.sender().map(ToString::to_string).unwrap_or_default();
        log.push(format!("{SIGNAL_AGENT_OWNER}{sender}"));
    }
    fn disconnect(&self) {
        self.log.lock().unwrap().push("Disconnect".into());
    }
    async fn connect_hidden_network(
        &self,
        name: String,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> Result<(), IwdError> {
        if name == "Nowhere" {
            logged(&self.log, format!("ConnectHidden {name}"));
            return Err(IwdError::NotFound("no such network".into()));
        }
        let asked = conn
            .call_method(
                header.sender().map(ToString::to_string),
                WIFI_AGENT,
                Some("net.connman.iwd.Agent"),
                "RequestPassphrase",
                &(ObjectPath::try_from(ATTIC_PATH).unwrap(),),
            )
            .await;
        let Ok(answer) = asked else {
            logged(
                &self.log,
                format!("ConnectHidden {name} without a password"),
            );
            return Err(IwdError::Aborted("no password".into()));
        };
        let password: String = answer.body().deserialize().unwrap();
        logged(&self.log, format!("ConnectHidden {name} {password}"));
        Ok(())
    }
}

struct Wps {
    log: Log,
    pushed: Mutex<u32>,
}
#[zbus::interface(name = "net.connman.iwd.SimpleConfiguration")]
impl Wps {
    fn push_button(&self) -> Result<(), IwdError> {
        logged(&self.log, "PushButton".into());
        let mut pushed = self.pushed.lock().unwrap();
        *pushed += 1;
        if *pushed == 1 {
            Ok(())
        } else {
            Err(IwdError::NotFound("no router".into()))
        }
    }
    fn cancel(&self) {
        logged(&self.log, "WpsCancel".into());
    }
}

struct Diag(Log);
#[zbus::interface(name = "net.connman.iwd.StationDiagnostic")]
impl Diag {
    fn get_diagnostics(&self) -> HashMap<String, OwnedValue> {
        self.0.lock().unwrap().push("GetDiagnostics".into());
        let mut m = HashMap::new();
        m.insert("RSSI".into(), OwnedValue::from(-55i16));
        m.insert("Frequency".into(), OwnedValue::from(5180u32));
        m.insert("RxBitrate".into(), OwnedValue::from(8660u32));
        m
    }
}

struct Network {
    log: Log,
    name: String,
    kind: String,
    known: Option<String>,
    path: &'static str,
    saved_password_is_old: AtomicBool,
}
#[zbus::interface(name = "net.connman.iwd.Network")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl Network {
    #[zbus(property)]
    fn name(&self) -> String {
        self.name.clone()
    }
    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        self.kind.clone()
    }
    #[zbus(property)]
    fn device(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(STATION_PATH).unwrap()
    }
    #[zbus(property)]
    fn known_network(&self) -> zbus::fdo::Result<OwnedObjectPath> {
        match &self.known {
            Some(k) => Ok(OwnedObjectPath::try_from(k.as_str()).unwrap()),
            None => Err(zbus::fdo::Error::Failed("none".into())),
        }
    }
    async fn connect(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> Result<(), IwdError> {
        if self.kind == "open" {
            logged(&self.log, format!("Connect {}", self.name));
            return Err(IwdError::NotFound("out of range".into()));
        }
        if self.saved_password_is_old.swap(false, Ordering::Relaxed) {
            logged(
                &self.log,
                format!("Connect {} with the saved password", self.name),
            );
            return Err(IwdError::Failed("the saved password is old".into()));
        }
        let asked = conn
            .call_method(
                header.sender().map(ToString::to_string),
                WIFI_AGENT,
                Some("net.connman.iwd.Agent"),
                "RequestPassphrase",
                &(ObjectPath::try_from(self.path).unwrap(),),
            )
            .await;
        let Ok(answer) = asked else {
            logged(
                &self.log,
                format!("Connect {} without a password", self.name),
            );
            return Err(IwdError::Aborted("no password".into()));
        };
        let password: String = answer.body().deserialize().unwrap();
        logged(&self.log, format!("Connect {} {password}", self.name));
        if password == RIGHT_PASSWORD {
            Ok(())
        } else {
            Err(IwdError::Failed("wrong password".into()))
        }
    }
}

struct KnownNet(Log);
#[zbus::interface(name = "net.connman.iwd.KnownNetwork")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl KnownNet {
    #[zbus(property)]
    fn name(&self) -> String {
        "Home".into()
    }
    #[zbus(property, name = "Type")]
    fn kind(&self) -> String {
        "psk".into()
    }
    #[zbus(property)]
    fn auto_connect(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn set_auto_connect(&mut self, on: bool) {
        logged(&self.0, format!("Set AutoConnect {on}"));
    }
    #[zbus(property)]
    fn last_connected_time(&self) -> String {
        "2026-11-14T08:00:00Z".into()
    }
    fn forget(&self) {
        self.0.lock().unwrap().push("Forget".into());
    }
}

struct BtAdapter {
    log: Log,
}
#[zbus::interface(name = "org.bluez.Adapter1")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl BtAdapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn set_powered(&mut self, powered: bool) {
        self.log
            .lock()
            .unwrap()
            .push(format!("Set Powered {powered}"));
    }
    #[zbus(property)]
    fn discovering(&self) -> bool {
        false
    }
    fn start_discovery(&self) {
        self.log.lock().unwrap().push("StartDiscovery".into());
    }
    fn stop_discovery(&self) {
        logged(&self.log, "StopDiscovery".into());
    }
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its arguments owned"
    )]
    fn remove_device(&self, device: ObjectPath<'_>) {
        logged(&self.log, format!("RemoveDevice {device}"));
    }
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its arguments owned"
    )]
    fn set_discovery_filter(&self, filter: HashMap<String, OwnedValue>) {
        self.log
            .lock()
            .unwrap()
            .push(format!("SetDiscoveryFilter {}", filter.len()));
    }
}

struct BtDevice {
    log: Log,
    name: String,
    icon: String,
    paired: bool,
    connected: bool,
}
#[zbus::interface(name = "org.bluez.Device1")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl BtDevice {
    #[zbus(property)]
    fn adapter(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from("/org/bluez/hci0").unwrap()
    }
    #[zbus(property)]
    fn name(&self) -> String {
        self.name.clone()
    }
    #[zbus(property)]
    fn address(&self) -> String {
        "AA:BB:CC:DD:EE:FF".into()
    }
    #[zbus(property)]
    fn icon(&self) -> String {
        self.icon.clone()
    }
    #[zbus(property)]
    fn paired(&self) -> bool {
        self.paired
    }
    #[zbus(property)]
    fn connected(&self) -> bool {
        self.connected
    }
    fn connect(&self) {
        logged(&self.log, format!("Connect {}", self.name));
    }
    fn disconnect(&self) {
        logged(&self.log, format!("Disconnect {}", self.name));
    }
    fn cancel_pairing(&self) {
        logged(&self.log, format!("CancelPairing {}", self.name));
    }
    #[zbus(property)]
    fn set_trusted(&mut self, trusted: bool) {
        logged(&self.log, format!("Set Trusted {trusted} {}", self.name));
    }
    #[zbus(property)]
    fn trusted(&self) -> bool {
        self.paired
    }
    async fn pair(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] conn: &Connection,
    ) -> Result<(), BluezError> {
        let path = header.path().unwrap().to_owned();
        let confirmed = conn
            .call_method(
                header.sender().map(ToString::to_string),
                BT_AGENT,
                Some("org.bluez.Agent1"),
                "RequestConfirmation",
                &(path, 123_456u32),
            )
            .await;
        logged(
            &self.log,
            format!(
                "Pair {} {}",
                self.name,
                if confirmed.is_ok() {
                    "confirmed"
                } else {
                    "refused"
                }
            ),
        );
        confirmed
            .map(|_| ())
            .map_err(|_| BluezError::AuthenticationCanceled("refused".into()))
    }
}

struct BtAgentManager(Log);
#[zbus::interface(name = "org.bluez.AgentManager1")]
impl BtAgentManager {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its arguments owned"
    )]
    fn register_agent(&self, agent: ObjectPath<'_>, capability: String) {
        logged(&self.0, format!("RegisterAgent {agent} {capability}"));
    }
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its arguments owned"
    )]
    fn unregister_agent(&self, agent: ObjectPath<'_>) {
        logged(&self.0, format!("UnregisterAgent {agent}"));
    }
}

struct Battery;
#[zbus::interface(name = "org.bluez.Battery1")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl Battery {
    #[zbus(property)]
    fn percentage(&self) -> u8 {
        64
    }
}

async fn serve_wps(server: &zbus::ObjectServer, log: &Log) {
    let wps = Wps {
        log: Arc::clone(log),
        pushed: Mutex::new(0),
    };
    server.at(STATION_PATH, wps).await.unwrap();
}

async fn serve_networks(server: &zbus::ObjectServer, log: &Log) {
    for (name, kind, path, known, saved_password_is_old) in [
        ("Home", "psk", HOME_PATH, Some(KNOWN_HOME_PATH), false),
        ("Cafe", "open", CAFE_PATH, None, false),
        ("Attic", "psk", ATTIC_PATH, None, false),
        ("Loft", "psk", LOFT_PATH, Some(KNOWN_LOFT_PATH), true),
    ] {
        let network = Network {
            log: Arc::clone(log),
            name: name.into(),
            kind: kind.into(),
            known: known.map(Into::into),
            path,
            saved_password_is_old: AtomicBool::new(saved_password_is_old),
        };
        server.at(path, network).await.unwrap();
    }
}

async fn serve_iwd(address: &str, log: &Log) -> Connection {
    let iwd = zbus::connection::Builder::address(address)
        .unwrap()
        .name("net.connman.iwd")
        .unwrap()
        .build()
        .await
        .unwrap();
    let server = iwd.object_server();
    server.at("/", zbus::fdo::ObjectManager).await.unwrap();
    server
        .at("/net/connman/iwd", AgentManager(Arc::clone(log)))
        .await
        .unwrap();
    server.at("/net/connman/iwd/0", IwdAdapter).await.unwrap();
    server
        .at(STATION_PATH, IwdDevice(Arc::clone(log)))
        .await
        .unwrap();
    let station = Station {
        log: Arc::clone(log),
        state: "connected".into(),
        connected: HOME_PATH.into(),
        scanning: false,
        unheard: None,
    };
    server.at(STATION_PATH, station).await.unwrap();
    serve_wps(server, log).await;
    server
        .at(STATION_PATH, Diag(Arc::clone(log)))
        .await
        .unwrap();
    serve_networks(server, log).await;
    server
        .at("/net/connman/iwd/486f6d65_psk", KnownNet(Arc::clone(log)))
        .await
        .unwrap();
    iwd
}

async fn serve_bluez(address: &str, log: &Log) -> Connection {
    let bluez = zbus::connection::Builder::address(address)
        .unwrap()
        .name("org.bluez")
        .unwrap()
        .build()
        .await
        .unwrap();
    let server = bluez.object_server();
    server.at("/", zbus::fdo::ObjectManager).await.unwrap();
    server
        .at(
            "/org/bluez/hci0",
            BtAdapter {
                log: Arc::clone(log),
            },
        )
        .await
        .unwrap();
    let headset = BtDevice {
        log: Arc::clone(log),
        name: "Buds".into(),
        icon: "audio-headset".into(),
        paired: true,
        connected: true,
    };
    server.at(HEADSET_PATH, headset).await.unwrap();
    server.at(HEADSET_PATH, Battery).await.unwrap();
    let mouse = BtDevice {
        log: Arc::clone(log),
        name: "Mouse".into(),
        icon: "input-mouse".into(),
        paired: true,
        connected: false,
    };
    server.at(MOUSE_PATH, mouse).await.unwrap();
    let speaker = BtDevice {
        log: Arc::clone(log),
        name: "Speaker".into(),
        icon: "audio-card".into(),
        paired: false,
        connected: false,
    };
    server.at(SPEAKER_PATH, speaker).await.unwrap();
    server
        .at("/org/bluez", BtAgentManager(Arc::clone(log)))
        .await
        .unwrap();
    bluez
}

struct HotspotState(PathBuf);

impl HotspotState {
    fn on_with_one_waiting(name: &str) -> HotspotState {
        let path = env::temp_dir().join(format!("mars-core-hs-{}-{name}.json", process::id()));
        fs::write(&path, r#"{"state": "on", "pending": [{"mac": "aa"}]}"#).unwrap();
        HotspotState(path)
    }
}

impl Drop for HotspotState {
    fn drop(&mut self) {
        fs::remove_file(&self.0).ok();
    }
}

struct Fakes {
    log: Log,
    iwd: Connection,
    bluez: Connection,
    runtime: Runtime,
}

fn topic(core: &Core, name: &str) -> Value {
    snap(&core.socket(), name)
}

fn bar_shows_home_and_the_hotspot_wins_the_icon(core: &Core) {
    eventually(LONG_WAIT, || topic(core, "wifi.bar")["kind"] == "connected");
    let bar = topic(core, "wifi.bar");
    assert_eq!(
        (
            bar["name"].as_str(),
            bar["bars"].as_i64(),
            bar["hotspot"].as_bool()
        ),
        (Some("Home"), Some(4), Some(true))
    );
    assert_eq!(bar["tooltip"], "Personal Hotspot is on");
    assert_eq!(topic(core, "wifi.hotspot")["summary"], "On · 1 waiting");
    let wifi = topic(core, "wifi");
    assert_eq!(
        (wifi["sub"].as_str(), wifi["saved"].as_str()),
        (Some("Connected"), Some("1"))
    );
}

fn open_panel_reads_levels_and_numbers(core: &Core, ui: &mut Client) {
    ui.call("ui.shown", json!({"surfaces": ["wifi", "bluetooth"]}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || {
        topic(core, "wifi.networks").as_array().is_some_and(|rows| {
            rows.iter()
                .any(|n| n["name"] == "Cafe" && n["tooltip"] == "Weak signal (-78 dBm) · None")
        })
    });
    eventually(LONG_WAIT, || {
        topic(core, "wifi")["current"]["sub"] == "5 GHz · 866 Mb/s"
    });
    assert_eq!(topic(core, "wifi.link")["signal"], "Excellent · -55 dBm");
}

fn follows_iwd_changes(core: &Core, fakes: &Fakes) {
    fakes.runtime.block_on(async {
        let station = fakes
            .iwd
            .object_server()
            .interface::<_, Station>(STATION_PATH)
            .await
            .unwrap();
        station.get_mut().await.state = "disconnected".into();
        station
            .get()
            .await
            .state_changed(station.signal_emitter())
            .await
            .unwrap();
    });
    eventually(LONG_WAIT, || {
        topic(core, "wifi.bar")["kind"] == "disconnected"
    });
    let appeared = Network {
        log: Arc::clone(&fakes.log),
        name: "New".into(),
        kind: "psk".into(),
        known: None,
        path: "/net/connman/iwd/0/3/4e6577_psk",
        saved_password_is_old: AtomicBool::new(false),
    };
    fakes.runtime.block_on(async {
        fakes
            .iwd
            .object_server()
            .at(appeared.path, appeared)
            .await
            .unwrap();
    });
    eventually(LONG_WAIT, || {
        topic(core, "wifi.networks")
            .as_array()
            .is_some_and(|rows| rows.iter().any(|n| n["name"] == "New"))
    });
}

fn shows_the_headset_until_it_goes(core: &Core, fakes: &Fakes) {
    let bar = topic(core, "bluetooth.bar");
    assert_eq!(
        (bar["kind"].as_str(), bar["tooltip"].as_str()),
        (Some("connected"), Some("Buds"))
    );
    let rows = topic(core, "bluetooth.devices");
    let buds = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Buds")
        .unwrap();
    assert_eq!(
        (
            buds["battery"].as_i64(),
            buds["sub"].as_str(),
            buds["kind"].as_str()
        ),
        (Some(64), Some("Connected"), Some("Earbuds"))
    );
    fakes.runtime.block_on(async {
        fakes
            .bluez
            .object_server()
            .remove::<BtDevice, _>(HEADSET_PATH)
            .await
            .unwrap();
    });
    eventually(LONG_WAIT, || topic(core, "bluetooth.bar")["kind"] == "on");
}

fn acted_on_nothing(ui: &mut Client, log: &Log) {
    for (verb, args) in [
        ("wifi.join", json!({"network": CAFE_PATH})),
        ("wifi.power", json!({"on": false})),
        ("bluetooth.pair", json!({"device": SPEAKER_PATH})),
        ("bluetooth.power", json!({"on": false})),
    ] {
        let refused = ui.call(verb, args).unwrap().unwrap_err();
        assert_eq!(refused.code, "denied", "{verb}");
    }
    let calls = log.lock().unwrap().clone();
    assert!(
        calls.iter().all(|c| ONLY_GETTERS.contains(&c.as_str())),
        "only getters: {calls:?}"
    );
    assert!(
        ONLY_GETTERS
            .iter()
            .all(|getter| calls.iter().any(|c| c == getter)),
        "{calls:?}"
    );
}

#[test]
fn an_observing_core_only_reads_wifi_and_bluetooth() {
    let bus = Bus::start(BusKind::System);
    let fakes = Fakes::start(&bus);
    let hotspot = HotspotState::on_with_one_waiting("observe");
    let core = Core::start_with(
        &["--modules", "wifi,bluetooth", "--observe"],
        &[
            ("DBUS_SYSTEM_BUS_ADDRESS", &bus.address),
            ("MARS_HOTSPOT_STATE", hotspot.0.to_str().unwrap()),
        ],
    );
    bar_shows_home_and_the_hotspot_wins_the_icon(&core);
    let mut ui = core.client(Role::Ui);
    open_panel_reads_levels_and_numbers(&core, &mut ui);
    follows_iwd_changes(&core, &fakes);
    shows_the_headset_until_it_goes(&core, &fakes);
    acted_on_nothing(&mut ui, &fakes.log);
    drop(ui);
    drop(core);
    drop(fakes);
}

async fn serve_full_adapter(server: &zbus::ObjectServer, log: &Log, device_name: &str) {
    let adapter = BtAdapter {
        log: Arc::clone(log),
    };
    server.at("/org/bluez/hci0", adapter).await.unwrap();
    for number in 0..DEVICES_ON_A_FULL_ADAPTER {
        let device = BtDevice {
            log: Arc::clone(log),
            name: format!("{device_name} {number}"),
            icon: "audio-card".into(),
            paired: true,
            connected: false,
        };
        server.at(numbered_device(number), device).await.unwrap();
    }
}

async fn take_full_adapter(server: &zbus::ObjectServer) {
    for number in 0..DEVICES_ON_A_FULL_ADAPTER {
        let path = numbered_device(number);
        server.remove::<BtDevice, _>(path).await.unwrap();
    }
    server
        .remove::<BtAdapter, _>("/org/bluez/hci0")
        .await
        .unwrap();
}

fn numbered_device(number: usize) -> String {
    format!("/org/bluez/hci0/dev_{number:02}")
}

fn shows_every_device_named(core: &Core, device_name: &str) -> bool {
    let rows = topic(core, "bluetooth.devices");
    let shown = rows.as_array().map_or(0, |rows| {
        rows.iter()
            .filter(|row| {
                row["name"]
                    .as_str()
                    .is_some_and(|name| name.starts_with(device_name))
            })
            .count()
    });
    topic(core, "bluetooth")["state"] == "on" && shown == DEVICES_ON_A_FULL_ADAPTER
}

#[test]
fn an_adapter_that_drops_and_returns_while_core_is_frozen_is_still_there() {
    let bus = Bus::start(BusKind::System);
    let fakes = Fakes::start(&bus);
    let server = fakes.bluez.object_server();
    fakes.runtime.block_on(async {
        server
            .remove::<BtAdapter, _>("/org/bluez/hci0")
            .await
            .unwrap();
        serve_full_adapter(server, &fakes.log, "Before").await;
    });
    let core = Core::start_with(
        &["--modules", "bluetooth", "--observe"],
        &[("DBUS_SYSTEM_BUS_ADDRESS", &bus.address)],
    );
    eventually(LONG_WAIT, || shows_every_device_named(&core, "Before"));
    let frozen = Pid::from_raw(i32::try_from(core.pid()).unwrap()).unwrap();
    kill_process(frozen, Signal::STOP).unwrap();
    fakes.runtime.block_on(async {
        take_full_adapter(server).await;
        serve_full_adapter(server, &fakes.log, "After").await;
    });
    kill_process(frozen, Signal::CONT).unwrap();
    eventually(LONG_WAIT, || shows_every_device_named(&core, "After"));
}

impl Fakes {
    fn start(bus: &Bus) -> Fakes {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let log: Log = Arc::default();
        let iwd = runtime.block_on(serve_iwd(&bus.address, &log));
        let bluez = runtime.block_on(serve_bluez(&bus.address, &log));
        Fakes {
            log,
            iwd,
            bluez,
            runtime,
        }
    }

    fn saw(&self, line: &str) -> bool {
        self.log.lock().unwrap().iter().any(|l| l == line)
    }

    fn wait_for(&self, line: &str) {
        let deadline = Instant::now() + LONG_WAIT;
        while !self.saw(line) && Instant::now() < deadline {
            thread::sleep(LOG_POLL);
        }
        assert!(self.saw(line), "{line}: {:?}", self.log.lock().unwrap());
    }
}

struct Pending {
    client: Client,
    id: String,
}

impl Pending {
    fn send(core: &Core, verb: &str, args: Value) -> Pending {
        let mut client = core.client(Role::Ctl);
        let id = format!("pending-{verb}");
        client
            .send(&ToCore::Cmd {
                id: Some(id.clone()),
                verb: verb.into(),
                args,
            })
            .unwrap();
        Pending { client, id }
    }

    fn answer(mut self) -> Result<Value, CallError> {
        self.client.reply(&self.id).unwrap()
    }
}

fn prompt_of(core: &Core, kind: &str) -> Value {
    let mut found = Value::Null;
    eventually(LONG_WAIT, || {
        found = topic(core, "prompts")
            .as_array()
            .and_then(|rows| rows.iter().find(|p| p["kind"] == kind).cloned())
            .unwrap_or(Value::Null);
        !found.is_null()
    });
    found
}

fn no_prompts(core: &Core) -> bool {
    topic(core, "prompts").as_array().is_some_and(Vec::is_empty)
}

fn row_of(core: &Core, list: &str, id: &str) -> Value {
    topic(core, list)
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["id"] == id).cloned())
        .unwrap_or(Value::Null)
}

fn bar_signal_follows_the_level_agent(core: &Core, fakes: &Fakes) {
    fakes.wait_for(&format!(
        "RegisterSignalLevelAgent {SIGNAL_AGENT} [-60, -67, -74, -81]"
    ));
    let owner = fakes
        .log
        .lock()
        .unwrap()
        .iter()
        .find_map(|line| line.strip_prefix(SIGNAL_AGENT_OWNER).map(String::from))
        .unwrap();
    fakes.runtime.block_on(async {
        fakes
            .iwd
            .call_method(
                Some(owner.as_str()),
                SIGNAL_AGENT,
                Some("net.connman.iwd.SignalLevelAgent"),
                "Changed",
                &(ObjectPath::try_from(STATION_PATH).unwrap(), 2_u8),
            )
            .await
            .unwrap();
    });
    eventually(LONG_WAIT, || topic(core, "wifi.bar")["bars"] == 2);
}

fn wifi_switches_reach_iwd(ui: &mut Client, fakes: &Fakes) {
    fakes.wait_for(&format!("RegisterAgent {WIFI_AGENT}"));
    fakes.wait_for("Scan");
    let calls = [
        ("wifi.power", json!({"on": false}), "Set Powered false"),
        (
            "wifi.autojoin",
            json!({"known": KNOWN_HOME_PATH, "on": false}),
            "Set AutoConnect false",
        ),
        ("wifi.forget", json!({"known": KNOWN_HOME_PATH}), "Forget"),
        ("wifi.disconnect", json!({}), "Disconnect"),
        ("wifi.scan", json!({}), "Scan"),
    ];
    for (verb, args, effect) in calls {
        fakes.log.lock().unwrap().clear();
        assert_eq!(ui.call(verb, args).unwrap().unwrap(), json!({}), "{verb}");
        fakes.wait_for(effect);
    }
}

fn a_wrong_password_is_asked_again(core: &Core, ui: &mut Client, fakes: &Fakes) {
    let join = Pending::send(core, "wifi.join", json!({"network": ATTIC_PATH}));
    let asked = prompt_of(core, "wifi.passphrase");
    assert_eq!(
        (
            asked["network"].as_str(),
            asked["name"].as_str(),
            asked["note"].clone()
        ),
        (Some(ATTIC_PATH), Some("Attic"), Value::Null)
    );
    let row = row_of(core, "wifi.networks", ATTIC_PATH);
    assert_eq!(
        (
            row["sub"].as_str(),
            row["asking"].as_bool(),
            row["joining"].as_bool()
        ),
        (Some("Asking for the password"), Some(true), Some(true))
    );
    ui.call("prompt.answer", json!({"id": asked["id"], "text": "wrong"}))
        .unwrap()
        .unwrap();
    fakes.wait_for("Connect Attic wrong");
    let again = prompt_of(core, "wifi.passphrase");
    assert_ne!(again["id"], asked["id"]);
    assert_eq!(again["note"], "That password didn't work. Try again.");
    ui.call(
        "prompt.answer",
        json!({"id": again["id"], "text": RIGHT_PASSWORD}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(join.answer().unwrap(), json!({"joined": true}));
    assert!(fakes.saw("Connect Attic right"));
    assert!(no_prompts(core));
}

fn a_canceled_ask_ends_the_join_quietly(core: &Core, ui: &mut Client) {
    let join = Pending::send(core, "wifi.join", json!({"network": ATTIC_PATH}));
    let asked = prompt_of(core, "wifi.passphrase");
    ui.call("prompt.cancel", json!({"id": asked["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(join.answer().unwrap(), json!({"joined": false}));
    assert!(no_prompts(core));
    assert_eq!(
        row_of(core, "wifi.networks", ATTIC_PATH)["error"],
        Value::Null
    );
}

fn a_failed_join_says_why_on_its_row(core: &Core, ui: &mut Client) {
    let joined = ui
        .call("wifi.join", json!({"network": CAFE_PATH}))
        .unwrap()
        .unwrap();
    assert_eq!(joined, json!({"joined": false, "error": "Out of range"}));
    let row = row_of(core, "wifi.networks", CAFE_PATH);
    assert_eq!(
        (row["sub"].as_str(), row["error"].as_str()),
        (Some("Out of range"), Some("Out of range"))
    );
}

fn no_password_is_asked_for_with_the_panel_closed(core: &Core, ui: &mut Client, fakes: &Fakes) {
    ui.call("ui.shown", json!({"surfaces": []}))
        .unwrap()
        .unwrap();
    let joined = ui
        .call("wifi.join", json!({"network": ATTIC_PATH}))
        .unwrap()
        .unwrap();
    assert_eq!(joined, json!({"joined": false}));
    assert!(fakes.saw("Connect Attic without a password"));
    assert!(no_prompts(core));
}

fn bluetooth_discovers_while_shown(fakes: &Fakes) {
    fakes.wait_for(&format!("RegisterAgent {BT_AGENT} KeyboardDisplay"));
    fakes.wait_for("SetDiscoveryFilter 1");
    fakes.wait_for("StartDiscovery");
}

fn bluetooth_pairs_trusts_and_connects(core: &Core, ui: &mut Client, fakes: &Fakes) {
    let pair = Pending::send(core, "bluetooth.pair", json!({"device": SPEAKER_PATH}));
    let asked = prompt_of(core, "bt.confirm");
    assert_eq!(
        (
            asked["device"].as_str(),
            asked["name"].as_str(),
            asked["code"].as_str()
        ),
        (Some(SPEAKER_PATH), Some("Speaker"), Some("123456"))
    );
    assert_eq!(
        row_of(core, "bluetooth.devices", SPEAKER_PATH)["busy"],
        "pairing"
    );
    ui.call("prompt.answer", json!({"id": asked["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(pair.answer().unwrap(), json!({"paired": true}));
    for effect in [
        "Pair Speaker confirmed",
        "Set Trusted true Speaker",
        "Connect Speaker",
    ] {
        fakes.wait_for(effect);
    }
}

fn bluetooth_pairing_called_off(core: &Core, ui: &mut Client, fakes: &Fakes) {
    let pair = Pending::send(core, "bluetooth.pair", json!({"device": SPEAKER_PATH}));
    let asked = prompt_of(core, "bt.confirm");
    ui.call("prompt.cancel", json!({"id": asked["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(
        pair.answer().unwrap(),
        json!({"paired": false, "error": null})
    );
    fakes.wait_for("CancelPairing Speaker");
    assert!(fakes.saw("Pair Speaker refused"));
    assert!(no_prompts(core));
}

fn bluetooth_rows_and_switch_reach_bluez(ui: &mut Client, fakes: &Fakes) {
    let calls = [
        (
            "bluetooth.connect",
            json!({"device": MOUSE_PATH}),
            json!({"connected": true}),
            "Connect Mouse".to_string(),
        ),
        (
            "bluetooth.disconnect",
            json!({"device": HEADSET_PATH}),
            json!({"disconnected": true}),
            "Disconnect Buds".into(),
        ),
        (
            "bluetooth.forget",
            json!({"device": MOUSE_PATH}),
            json!({}),
            format!("RemoveDevice {MOUSE_PATH}"),
        ),
        (
            "bluetooth.power",
            json!({"on": false}),
            json!({}),
            "Set Powered false".into(),
        ),
    ];
    for (verb, args, reply, effect) in calls {
        assert_eq!(ui.call(verb, args).unwrap().unwrap(), reply, "{verb}");
        assert!(
            fakes.saw(&effect),
            "{verb}: {:?}",
            fakes.log.lock().unwrap()
        );
    }
    ui.call("ui.shown", json!({"surfaces": ["wifi"]}))
        .unwrap()
        .unwrap();
    fakes.wait_for("StopDiscovery");
}

#[test]
fn wifi_and_bluetooth_act_through_their_fakes() {
    let bus = Bus::start(BusKind::System);
    let fakes = Fakes::start(&bus);
    let hotspot = HotspotState::on_with_one_waiting("act");
    let session = Bus::start(BusKind::Session);
    let core = Core::start_with(
        &["--modules", "wifi,bluetooth"],
        &[
            ("DBUS_SYSTEM_BUS_ADDRESS", &bus.address),
            ("DBUS_SESSION_BUS_ADDRESS", &session.address),
            ("MARS_HOTSPOT_STATE", hotspot.0.to_str().unwrap()),
        ],
    );
    let mut ui = core.client(Role::Ui);
    ui.call("ui.shown", json!({"surfaces": ["wifi", "bluetooth"]}))
        .unwrap()
        .unwrap();
    bar_signal_follows_the_level_agent(&core, &fakes);
    bluetooth_discovers_while_shown(&fakes);
    wifi_switches_reach_iwd(&mut ui, &fakes);
    a_wrong_password_is_asked_again(&core, &mut ui, &fakes);
    a_canceled_ask_ends_the_join_quietly(&core, &mut ui);
    a_failed_join_says_why_on_its_row(&core, &mut ui);
    bluetooth_pairs_trusts_and_connects(&core, &mut ui, &fakes);
    bluetooth_pairing_called_off(&core, &mut ui, &fakes);
    bluetooth_rows_and_switch_reach_bluez(&mut ui, &fakes);
    no_password_is_asked_for_with_the_panel_closed(&core, &mut ui, &fakes);
    drop(ui);
    drop(core);
    drop(fakes);
}

fn a_hidden_network_is_joined_by_name(core: &Core, ui: &mut Client, fakes: &Fakes) {
    let joined = ui
        .call(
            "wifi.join_hidden",
            json!({"name": " Ghost ", "password": "pw123456"}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(joined, json!({}));
    assert!(fakes.saw("ConnectHidden Ghost pw123456"));
    let gone = ui
        .call(
            "wifi.join_hidden",
            json!({"name": "Nowhere", "password": ""}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (gone.code.as_str(), gone.msg.as_str()),
        ("failed", "No hidden network called “Nowhere” in range.")
    );
    let open = ui
        .call("wifi.join_hidden", json!({"name": "Ghost", "password": ""}))
        .unwrap()
        .unwrap_err();
    assert_eq!(open.msg, "That network needs a password.");
    assert!(fakes.saw("ConnectHidden Ghost without a password"));
    assert!(no_prompts(core));
}

fn a_code_joins_its_network(core: &Core, ui: &mut Client, fakes: &Fakes) {
    let began = Instant::now();
    let mut scan = |text: &str| ui.call("wifi.join_code", json!({"text": text})).unwrap();
    for (joining, effect) in [
        ("WIFI:T:WPA;S:Attic;P:right;;", "Connect Attic right"),
        ("WIFI:T:WPA;S:Loft;P:right;;", "Connect Loft right"),
        (
            "WIFI:T:WPA;S:Ghost;P:from a code;H:true;;",
            "ConnectHidden Ghost from a code",
        ),
    ] {
        assert_eq!(scan(joining).unwrap(), json!({}), "{joining}");
        assert!(fakes.saw(effect), "{effect}");
    }
    assert!(fakes.saw("Connect Loft with the saved password"));
    assert_eq!(scan("WIFI:T:WPA;S:Home;P:any;;").unwrap(), json!({}));
    assert!(!fakes.saw("Connect Home any"));
    for (refused, why) in [
        (
            "WIFI:T:WPA;S:Attic;P:wrong;;",
            "“Attic” didn’t take the password in this code.",
        ),
        ("WIFI:T:nopass;S:Cafe;;", "“Cafe” is out of range."),
        (
            "WIFI:T:WPA;S:Cafe;P:right;;",
            "The “Cafe” in range isn’t the one in this code.",
        ),
        (
            "WIFI:T:WPA;S:Elsewhere;P:right;;",
            "“Elsewhere” is out of range.",
        ),
        (
            "https://example.com",
            "This code isn’t for a Wi-Fi network.",
        ),
    ] {
        let error = scan(refused).unwrap_err();
        assert_eq!((error.code.as_str(), error.msg.as_str()), ("failed", why));
    }
    fakes.runtime.block_on(async {
        let server = fakes.iwd.object_server();
        let station = server.interface::<_, Station>(STATION_PATH).await.unwrap();
        station.get_mut().await.unheard = Some(Network {
            log: Arc::clone(&fakes.log),
            name: "Shed".into(),
            kind: "psk".into(),
            known: None,
            path: SHED_PATH,
            saved_password_is_old: AtomicBool::new(false),
        });
    });
    assert_eq!(scan("WIFI:T:WPA;S:Shed;P:right;;").unwrap(), json!({}));
    assert!(fakes.saw("Connect Shed right"));
    assert!(
        began.elapsed() < Duration::from_secs(10),
        "a search ends with its scans"
    );
    assert!(no_prompts(core));
    assert_eq!(topic(core, "wifi")["joining"], Value::Null);
}

fn wps_pushes_then_times_out_then_cancels(ui: &mut Client, fakes: &Fakes) {
    assert_eq!(
        ui.call("wifi.wps", json!({"on": true})).unwrap().unwrap(),
        json!({})
    );
    assert!(fakes.saw("PushButton"));
    let silent = ui
        .call("wifi.wps", json!({"on": true}))
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (silent.code.as_str(), silent.msg.as_str()),
        ("failed", "WPS didn't work: no router answered in time")
    );
    ui.call("wifi.wps", json!({"on": false})).unwrap().unwrap();
    fakes.wait_for("WpsCancel");
}

fn signing_in_opens_the_check_page(ui: &mut Client, opened: &std::path::Path) {
    assert_eq!(
        ui.call("wifi.signin", json!({})).unwrap().unwrap(),
        json!({})
    );
    eventually(LONG_WAIT, || {
        fs::read_to_string(opened).is_ok_and(|text| text.trim() == "http://neverssl.com")
    });
}

#[test]
fn hidden_networks_wps_and_sign_in_reach_their_fakes() {
    let bus = Bus::start(BusKind::System);
    let fakes = Fakes::start(&bus);
    let bin = env::temp_dir().join(format!("mars-core-wifi-bin-{}", process::id()));
    common::remove_dir_if_present(&bin);
    fs::create_dir_all(&bin).unwrap();
    let opened = bin.join("opened");
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$1\" > {}\n", opened.display());
    fs::write(bin.join("xdg-open"), script).unwrap();
    fs::set_permissions(
        bin.join("xdg-open"),
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap());
    let no_apps = bin.join("no-apps").display().to_string();
    let session = FakeUserManager::start();
    let core = Core::start_with(
        &["--modules", "wifi,spawn"],
        &[
            ("DBUS_SYSTEM_BUS_ADDRESS", &bus.address),
            ("DBUS_SESSION_BUS_ADDRESS", session.address()),
            ("PATH", &path),
            ("XDG_DATA_HOME", &no_apps),
            ("XDG_DATA_DIRS", &no_apps),
            ("XDG_CONFIG_HOME", &no_apps),
        ],
    );
    let mut ui = core.client(Role::Ui);
    ui.call("ui.shown", json!({"surfaces": ["wifi"]}))
        .unwrap()
        .unwrap();
    fakes.wait_for(&format!("RegisterAgent {WIFI_AGENT}"));
    a_hidden_network_is_joined_by_name(&core, &mut ui, &fakes);
    a_code_joins_its_network(&core, &mut ui, &fakes);
    wps_pushes_then_times_out_then_cancels(&mut ui, &fakes);
    signing_in_opens_the_check_page(&mut ui, &opened);
    drop(ui);
    drop(core);
    drop(fakes);
    common::remove_dir_if_present(&bin);
}
