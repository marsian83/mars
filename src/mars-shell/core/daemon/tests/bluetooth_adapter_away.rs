#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::bluez::Adapter;
use common::{Bus, BusKind, Core, LONG_WAIT, eventually, snap};
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use zbus::Connection;
use zbus::zvariant::OwnedObjectPath;

const ADAPTER_PATH: &str = "/org/bluez/hci0";
const EARBUDS: Device = Device {
    path: "/org/bluez/hci0/dev_AA_00_00_00_00_01",
    address: "AA:00:00:00:00:01",
};
const SPEAKER: Device = Device {
    path: "/org/bluez/hci0/dev_AA_00_00_00_00_02",
    address: "AA:00:00:00:00:02",
};

struct MonitorManager(Arc<AtomicUsize>);
#[zbus::interface(name = "org.bluez.AdvertisementMonitorManager1")]
impl MonitorManager {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its arguments owned"
    )]
    fn register_monitor(&self, app: OwnedObjectPath) {
        assert!(app.as_str().ends_with("bluetooth_nearby"));
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Clone, Copy)]
struct Device {
    path: &'static str,
    address: &'static str,
}
#[zbus::interface(name = "org.bluez.Device1")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods and properties through &self"
)]
impl Device {
    #[zbus(property)]
    fn adapter(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(ADAPTER_PATH).unwrap()
    }
    #[zbus(property)]
    fn address(&self) -> String {
        self.address.into()
    }
    #[zbus(property)]
    fn paired(&self) -> bool {
        true
    }
}

struct Bluez {
    monitors_registered: Arc<AtomicUsize>,
    conn: Connection,
    runtime: Runtime,
}

impl Bluez {
    fn start(bus: &Bus) -> Bluez {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let conn = runtime.block_on(async {
            zbus::connection::Builder::address(bus.address.as_str())
                .unwrap()
                .serve_at("/", zbus::fdo::ObjectManager)
                .unwrap()
                .name("org.bluez")
                .unwrap()
                .build()
                .await
                .unwrap()
        });
        let bluez = Bluez {
            monitors_registered: Arc::default(),
            conn,
            runtime,
        };
        bluez.plug_adapter_in();
        bluez.show_devices();
        bluez
    }

    fn plug_adapter_in(&self) {
        let server = self.conn.object_server();
        let manager = MonitorManager(Arc::clone(&self.monitors_registered));
        self.runtime.block_on(async {
            server.at(ADAPTER_PATH, Adapter).await.unwrap();
            server.at(ADAPTER_PATH, manager).await.unwrap();
        });
    }

    fn show_devices(&self) {
        let server = self.conn.object_server();
        self.runtime.block_on(async {
            for device in [EARBUDS, SPEAKER] {
                server.at(device.path, device).await.unwrap();
            }
        });
    }

    fn pull_adapter_out(&self) {
        let server = self.conn.object_server();
        self.runtime.block_on(async {
            for device in [EARBUDS, SPEAKER] {
                server.remove::<Device, _>(device.path).await.unwrap();
            }
            server
                .remove::<MonitorManager, _>(ADAPTER_PATH)
                .await
                .unwrap();
            server.remove::<Adapter, _>(ADAPTER_PATH).await.unwrap();
        });
    }

    fn remove_device(&self, device: Device) {
        let server = self.conn.object_server();
        self.runtime
            .block_on(server.remove::<Device, _>(device.path))
            .unwrap();
    }

    fn monitors_registered(&self) -> usize {
        self.monitors_registered.load(Ordering::SeqCst)
    }
}

fn start(bus: &Bus) -> Core {
    let folder = bus.dir.to_str().unwrap();
    Core::start_with(
        &["--modules", "bluetooth,bluetooth-nearby"],
        &[
            ("DBUS_SYSTEM_BUS_ADDRESS", bus.address.as_str()),
            ("XDG_RUNTIME_DIR", folder),
        ],
    )
}

fn paired_through_an_adapter(core: &Core) -> Option<usize> {
    let paired = snap(&core.socket(), "bluetooth.paired");
    (paired["available"] == true).then(|| paired["devices"].as_array().unwrap().len())
}

#[test]
fn a_pulled_out_adapter_keeps_its_products_and_an_unpaired_device_loses_its_own() {
    let bus = Bus::start(BusKind::System);
    let bluez = Bluez::start(&bus);
    let mut core = start(&bus);
    core.stop();
    let remembered: PathBuf = core.dir.join("state/mars/bluetooth-products.json");
    fs::create_dir_all(remembered.parent().unwrap()).unwrap();
    let both = json!({EARBUDS.address: "acme-buds/black", SPEAKER.address: "acme-boom"});
    fs::write(&remembered, both.to_string()).unwrap();
    core.restart();
    eventually(LONG_WAIT, || paired_through_an_adapter(&core) == Some(2));

    bluez.pull_adapter_out();
    eventually(LONG_WAIT, || paired_through_an_adapter(&core).is_none());
    bluez.plug_adapter_in();
    eventually(LONG_WAIT, || paired_through_an_adapter(&core) == Some(0));
    bluez.show_devices();
    eventually(LONG_WAIT, || paired_through_an_adapter(&core) == Some(2));

    bluez.remove_device(SPEAKER);
    let earbuds_only = json!({EARBUDS.address: "acme-buds/black"});
    eventually(LONG_WAIT, || {
        let kept: Value = serde_json::from_slice(&fs::read(&remembered).unwrap()).unwrap();
        kept == earbuds_only
    });
}

#[test]
fn nearby_devices_are_watched_for_again_once_the_adapter_is_back() {
    let bus = Bus::start(BusKind::System);
    let bluez = Bluez::start(&bus);
    let core = start(&bus);
    eventually(LONG_WAIT, || {
        paired_through_an_adapter(&core).is_some() && bluez.monitors_registered() == 1
    });
    bluez.pull_adapter_out();
    eventually(LONG_WAIT, || paired_through_an_adapter(&core).is_none());
    bluez.plug_adapter_in();
    eventually(LONG_WAIT, || bluez.monitors_registered() == 2);
}
