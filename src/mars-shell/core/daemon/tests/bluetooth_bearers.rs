#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::{env, fs, process};

use common::bluez::Adapter;
use common::{Bus, BusKind, Core, LONG_WAIT, eventually, remove_dir_if_present, snap};
use mars_core_proto::Role;
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use zbus::Connection;
use zbus::zvariant::OwnedObjectPath;

const ADAPTER_PATH: &str = "/org/bluez/hci0";
const SPEAKER_PATH: &str = "/org/bluez/hci0/dev_AA_00_00_00_00_40";
const SPEAKER_NAME_OVER_LE: &str = "Amp 40 [LE]";
const AUDIO_SINK: &str = "0000110b-0000-1000-8000-00805f9b34fb";

type Log = Arc<Mutex<Vec<String>>>;

struct Speaker(Log);
#[zbus::interface(name = "org.bluez.Device1")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl Speaker {
    #[zbus(property)]
    fn adapter(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(ADAPTER_PATH).unwrap()
    }
    #[zbus(property)]
    fn address(&self) -> String {
        "AA:00:00:00:00:40".into()
    }
    #[zbus(property)]
    fn name(&self) -> String {
        SPEAKER_NAME_OVER_LE.into()
    }
    #[zbus(property)]
    fn alias(&self) -> String {
        SPEAKER_NAME_OVER_LE.into()
    }
    #[zbus(property)]
    fn icon(&self) -> String {
        "audio-card".into()
    }
    #[zbus(property, name = "UUIDs")]
    fn services(&self) -> Vec<String> {
        vec![AUDIO_SINK.into()]
    }
    #[zbus(property)]
    fn paired(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn connected(&self) -> bool {
        true
    }
    fn connect(&self) {
        self.0.lock().unwrap().push("Connect".into());
    }
    fn disconnect(&self) {
        self.0.lock().unwrap().push("Disconnect".into());
    }
}

struct ClassicBearer {
    connected: bool,
}
#[zbus::interface(name = "org.bluez.Bearer.BREDR1")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl ClassicBearer {
    #[zbus(property)]
    fn paired(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn connected(&self) -> bool {
        self.connected
    }
}

struct Bluez {
    calls: Log,
    conn: Connection,
    runtime: Runtime,
}

impl Bluez {
    fn with_only_the_le_link_up(bus: &Bus) -> Bluez {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let calls = Log::default();
        let speaker = Speaker(Arc::clone(&calls));
        let conn = runtime.block_on(async {
            zbus::connection::Builder::address(bus.address.as_str())
                .unwrap()
                .serve_at("/", zbus::fdo::ObjectManager)
                .unwrap()
                .serve_at(ADAPTER_PATH, Adapter)
                .unwrap()
                .serve_at(SPEAKER_PATH, speaker)
                .unwrap()
                .serve_at(SPEAKER_PATH, ClassicBearer { connected: false })
                .unwrap()
                .name("org.bluez")
                .unwrap()
                .build()
                .await
                .unwrap()
        });
        Bluez {
            calls,
            conn,
            runtime,
        }
    }

    fn set_classic_link(&self, up: bool) {
        self.runtime.block_on(async {
            let bearer = self
                .conn
                .object_server()
                .interface::<_, ClassicBearer>(SPEAKER_PATH)
                .await
                .unwrap();
            bearer.get_mut().await.connected = up;
            bearer
                .get()
                .await
                .connected_changed(bearer.signal_emitter())
                .await
                .unwrap();
        });
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

fn topic(core: &Core, name: &str) -> Value {
    snap(&core.socket(), name)
}

fn speaker_row(core: &Core) -> Value {
    topic(core, "bluetooth.devices")
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == SPEAKER_PATH).cloned())
        .unwrap_or(Value::Null)
}

fn connected_where(core: &Core) -> Value {
    let bar = topic(core, "bluetooth.bar");
    json!({
        "row": speaker_row(core)["connected"],
        "bar": bar["kind"],
        "bar_names": bar["devices"],
        "paired": topic(core, "bluetooth.paired")["devices"][0]["connected"],
    })
}

fn start(bus: &Bus) -> Core {
    start_with(bus, &[])
}

fn start_with(bus: &Bus, env: &[(&str, &str)]) -> Core {
    let env = [&[("DBUS_SYSTEM_BUS_ADDRESS", bus.address.as_str())], env].concat();
    let core = Core::start_with(&["--modules", "bluetooth"], &env);
    eventually(LONG_WAIT, || !speaker_row(&core).is_null());
    core
}

fn through_the_front_door(core: &Core, words: &[&str]) {
    UnixDatagram::unbound()
        .unwrap()
        .send_to(words.join("\0").as_bytes(), core.front())
        .unwrap();
}

#[test]
fn a_classic_speaker_is_connected_only_while_its_classic_link_is_up() {
    let bus = Bus::start(BusKind::System);
    let bluez = Bluez::with_only_the_le_link_up(&bus);
    let core = start(&bus);
    let not_connected = json!({"row": false, "bar": "on", "bar_names": [], "paired": false});
    assert_eq!(connected_where(&core), not_connected);
    bluez.set_classic_link(true);
    let connected =
        json!({"row": true, "bar": "connected", "bar_names": ["Amp 40"], "paired": true});
    eventually(LONG_WAIT, || connected_where(&core) == connected);
    bluez.set_classic_link(false);
    eventually(LONG_WAIT, || connected_where(&core) == not_connected);
}

#[test]
fn connect_and_disconnect_reach_a_speaker_whose_le_link_alone_is_up() {
    let bus = Bus::start(BusKind::System);
    let bluez = Bluez::with_only_the_le_link_up(&bus);
    let core = start(&bus);
    let mut ui = core.client(Role::Ui);
    let device = json!({"device": SPEAKER_PATH});
    assert_eq!(
        ui.call("bluetooth.connect", device.clone())
            .unwrap()
            .unwrap(),
        json!({"connected": true})
    );
    assert_eq!(
        ui.call("bluetooth.disconnect", device).unwrap().unwrap(),
        json!({"disconnected": true})
    );
    assert_eq!(bluez.calls(), ["Connect", "Disconnect"]);
}

#[test]
fn the_front_door_knows_a_speaker_by_its_name_without_the_le_ending() {
    let bus = Bus::start(BusKind::System);
    let bluez = Bluez::with_only_the_le_link_up(&bus);
    let core = start(&bus);
    through_the_front_door(&core, &["send", "bluetooth", "connect", "amp", "40"]);
    eventually(LONG_WAIT, || bluez.calls() == ["Connect"]);
    bluez.set_classic_link(true);
    eventually(LONG_WAIT, || {
        let row = speaker_row(&core);
        row["connected"] == true && row["busy"].is_null()
    });
    through_the_front_door(&core, &["send", "bluetooth", "disconnect", "amp", "40"]);
    eventually(LONG_WAIT, || bluez.calls() == ["Connect", "Disconnect"]);
}

struct KernelBattery {
    root: PathBuf,
}

impl KernelBattery {
    fn of_the_speaker(percent: i64, status: &str) -> KernelBattery {
        let root = env::temp_dir().join(format!(
            "mars-kernel-battery-{}-{percent}-{status}",
            process::id()
        ));
        remove_dir_if_present(&root);
        let battery = KernelBattery { root };
        let device = battery.supply().join("device");
        fs::create_dir_all(&device).unwrap();
        fs::write(device.join("uevent"), "HID_UNIQ=aa:00:00:00:00:40\n").unwrap();
        battery.report(percent, status);
        battery
    }

    fn supply(&self) -> PathBuf {
        self.root.join("sys/class/power_supply/controller")
    }

    fn report(&self, percent: i64, status: &str) {
        let uevent = format!("POWER_SUPPLY_STATUS={status}\nPOWER_SUPPLY_CAPACITY={percent}\n");
        fs::write(self.supply().join("uevent"), uevent).unwrap();
    }

    fn put_on_a_cable(&self) {
        let about = "HID_ID=0003:0000054C:00000CE6\nHID_UNIQ=aa:00:00:00:00:40\n";
        fs::write(self.supply().join("device/uevent"), about).unwrap();
    }

    fn root(&self) -> &Path {
        &self.root
    }
}

impl Drop for KernelBattery {
    fn drop(&mut self) {
        remove_dir_if_present(&self.root);
    }
}

#[test]
fn a_connected_device_shows_the_kernels_battery_and_reads_it_again_when_the_panel_opens() {
    let bus = Bus::start(BusKind::System);
    let bluez = Bluez::with_only_the_le_link_up(&bus);
    let battery = KernelBattery::of_the_speaker(15, "Discharging");
    let core = start_with(&bus, &[("MARS_SYSROOT", battery.root().to_str().unwrap())]);
    let charge = || {
        let row = speaker_row(&core);
        json!([row["battery"], row["charging"], row["low"]])
    };
    assert_eq!(charge(), json!([null, false, false]));
    bluez.set_classic_link(true);
    eventually(LONG_WAIT, || charge() == json!([15, false, true]));
    battery.report(20, "Charging");
    core.client(Role::Ui)
        .call("ui.shown", json!({"surfaces": ["bluetooth"]}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || charge() == json!([20, true, false]));
}

#[test]
fn a_paired_device_on_a_cable_is_shown_with_its_battery_until_it_connects() {
    let bus = Bus::start(BusKind::System);
    let bluez = Bluez::with_only_the_le_link_up(&bus);
    let battery = KernelBattery::of_the_speaker(15, "Charging");
    battery.put_on_a_cable();
    let core = start_with(&bus, &[("MARS_SYSROOT", battery.root().to_str().unwrap())]);
    let shown = || {
        let row = speaker_row(&core);
        json!([
            row["sub"],
            row["wired"],
            row["connected"],
            row["battery"],
            row["charging"]
        ])
    };
    let on_a_cable = json!(["Connected by cable", true, false, 15, true]);
    eventually(LONG_WAIT, || shown() == on_a_cable);
    bluez.set_classic_link(true);
    let wireless = json!(["Connected", false, true, 15, true]);
    eventually(LONG_WAIT, || shown() == wireless);
}
