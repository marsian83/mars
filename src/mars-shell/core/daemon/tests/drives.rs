#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]
#![expect(
    clippy::needless_pass_by_value,
    reason = "zbus hands a method its arguments owned"
)]
#![expect(
    clippy::used_underscore_binding,
    reason = "zbus's interface macro passes on the fakes' arguments they ignore"
)]

pub mod common;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use common::{Bus, BusKind, Core, LONG_WAIT, calls, eventually, logging_script, snap};
use mars_core_proto::client::Client;
use mars_core_proto::{FromCore, Role};
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use zbus::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const LIST: &str = "drives.list/all";
const CONNECTING: &str = "drives.connecting";
const SERVERS: &str = "drives.servers";
const BLOCKS: &str = "/org/freedesktop/UDisks2/block_devices";
const DRIVES: &str = "/org/freedesktop/UDisks2/drives";
const SHARE: &str = "smb-share:server=nas,share=photos";
const NOBODY: &str = "/";

type Log = Arc<Mutex<Vec<String>>>;

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.UDisks2.Error")]
enum UdisksError {
    #[zbus(error)]
    ZBus(zbus::Error),
    DeviceBusy(String),
}

fn object(path: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(path.to_string()).unwrap()
}

fn mount_point(path: &str) -> Vec<u8> {
    let mut bytes = path.as_bytes().to_vec();
    bytes.push(0);
    bytes
}

fn quiet(options: &HashMap<String, OwnedValue>) -> bool {
    options
        .get("auth.no_user_interaction")
        .and_then(|value| bool::try_from(value).ok())
        .unwrap_or(false)
}

struct Block {
    drive: String,
    backing: String,
    size: u64,
    label: String,
    kind: String,
    ignore: bool,
}

#[zbus::interface(name = "org.freedesktop.UDisks2.Block")]
impl Block {
    #[zbus(property)]
    fn drive(&self) -> OwnedObjectPath {
        object(&self.drive)
    }
    #[zbus(property)]
    fn crypto_backing_device(&self) -> OwnedObjectPath {
        object(&self.backing)
    }
    #[zbus(property)]
    fn size(&self) -> u64 {
        self.size
    }
    #[zbus(property)]
    fn id_label(&self) -> String {
        self.label.clone()
    }
    #[zbus(property)]
    fn id_type(&self) -> String {
        self.kind.clone()
    }
    #[zbus(property)]
    fn hint_ignore(&self) -> bool {
        self.ignore
    }
}

struct Filesystem {
    id: String,
    log: Log,
    busy: Arc<AtomicBool>,
    mounted_at: Option<String>,
}

#[zbus::interface(name = "org.freedesktop.UDisks2.Filesystem")]
impl Filesystem {
    #[zbus(property)]
    fn mount_points(&self) -> Vec<Vec<u8>> {
        self.mounted_at.iter().map(|at| mount_point(at)).collect()
    }
    fn mount(&self, options: HashMap<String, OwnedValue>) -> String {
        let line = format!("Mount {} quiet={}", self.id, quiet(&options));
        self.log.lock().unwrap().push(line);
        format!("/run/media/me/{}", self.id)
    }
    fn unmount(&self, options: HashMap<String, OwnedValue>) -> Result<(), UdisksError> {
        let line = format!("Unmount {} quiet={}", self.id, quiet(&options));
        self.log.lock().unwrap().push(line);
        if self.busy.load(Ordering::Relaxed) {
            return Err(UdisksError::DeviceBusy("target is busy".into()));
        }
        Ok(())
    }
}

struct Encrypted;

#[zbus::interface(name = "org.freedesktop.UDisks2.Encrypted")]
impl Encrypted {
    #[expect(clippy::unused_self, reason = "zbus's interface methods take &self")]
    #[zbus(property)]
    fn cleartext_device(&self) -> OwnedObjectPath {
        object(NOBODY)
    }
}

struct Drive {
    id: String,
    log: Log,
    model: String,
    bus: String,
    removable: bool,
}

#[zbus::interface(name = "org.freedesktop.UDisks2.Drive")]
impl Drive {
    #[zbus(property)]
    fn model(&self) -> String {
        self.model.clone()
    }
    #[zbus(property)]
    fn connection_bus(&self) -> String {
        self.bus.clone()
    }
    #[zbus(property)]
    fn removable(&self) -> bool {
        self.removable
    }
    #[zbus(property)]
    fn ejectable(&self) -> bool {
        self.removable
    }
    #[zbus(property)]
    fn can_power_off(&self) -> bool {
        self.removable
    }
    fn eject(&self, _options: HashMap<String, OwnedValue>) {
        self.log.lock().unwrap().push(format!("Eject {}", self.id));
    }
    fn power_off(&self, _options: HashMap<String, OwnedValue>) {
        self.log
            .lock()
            .unwrap()
            .push(format!("PowerOff {}", self.id));
    }
}

struct Udisks {
    log: Log,
    busy: Arc<AtomicBool>,
    bus: Connection,
    runtime: Runtime,
}

impl Udisks {
    fn start(bus: &Bus) -> Udisks {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let log = Log::default();
        let busy = Arc::new(AtomicBool::new(false));
        let connection = runtime.block_on(serve(&bus.address, &log, &busy));
        Udisks {
            log,
            busy,
            bus: connection,
            runtime,
        }
    }

    fn calls(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    fn peers(&self) -> usize {
        self.runtime.block_on(async {
            let names = zbus::fdo::DBusProxy::new(&self.bus)
                .await
                .unwrap()
                .list_names()
                .await
                .unwrap();
            names.iter().filter(|name| name.starts_with(':')).count()
        })
    }
}

struct Volume<'name> {
    id: &'name str,
    drive: &'name str,
    label: &'name str,
    mounted_at: Option<&'name str>,
    ignore: bool,
}

async fn serve_volume(
    server: &zbus::ObjectServer,
    volume: &Volume<'_>,
    log: &Log,
    busy: &Arc<AtomicBool>,
) {
    let path = format!("{BLOCKS}/{}", volume.id);
    let block = Block {
        drive: format!("{DRIVES}/{}", volume.drive),
        backing: NOBODY.into(),
        size: 64_000_000_000,
        label: volume.label.into(),
        kind: "vfat".into(),
        ignore: volume.ignore,
    };
    server.at(path.as_str(), block).await.unwrap();
    let filesystem = Filesystem {
        id: volume.id.into(),
        log: Arc::clone(log),
        busy: Arc::clone(busy),
        mounted_at: volume.mounted_at.map(String::from),
    };
    server.at(path.as_str(), filesystem).await.unwrap();
}

async fn serve_drive(server: &zbus::ObjectServer, id: &str, bus: &str, log: &Log) {
    let drive = Drive {
        id: id.into(),
        log: Arc::clone(log),
        model: format!("{id} model"),
        bus: bus.into(),
        removable: !bus.is_empty(),
    };
    server
        .at(format!("{DRIVES}/{id}").as_str(), drive)
        .await
        .unwrap();
}

fn volumes() -> [Volume<'static>; 5] {
    [
        Volume {
            id: "sdb1",
            drive: "Stick",
            label: "PHOTOS",
            mounted_at: Some("/run/media/me/PHOTOS"),
            ignore: false,
        },
        Volume {
            id: "sdb2",
            drive: "Stick",
            label: "MORE",
            mounted_at: Some("/run/media/me/MORE"),
            ignore: false,
        },
        Volume {
            id: "mmcblk0p1",
            drive: "Card",
            label: "",
            mounted_at: None,
            ignore: false,
        },
        Volume {
            id: "nvme0n1p2",
            drive: "Nvme",
            label: "root",
            mounted_at: Some("/"),
            ignore: false,
        },
        Volume {
            id: "nvme0n1p5",
            drive: "Nvme",
            label: "hidden",
            mounted_at: None,
            ignore: true,
        },
    ]
}

async fn serve(address: &str, log: &Log, busy: &Arc<AtomicBool>) -> Connection {
    let udisks = zbus::connection::Builder::address(address)
        .unwrap()
        .name("org.freedesktop.UDisks2")
        .unwrap()
        .build()
        .await
        .unwrap();
    let server = udisks.object_server();
    server
        .at("/org/freedesktop/UDisks2", zbus::fdo::ObjectManager)
        .await
        .unwrap();
    serve_drive(server, "Stick", "usb", log).await;
    serve_drive(server, "Card", "sdio", log).await;
    serve_drive(server, "Nvme", "", log).await;
    for volume in &volumes() {
        serve_volume(server, volume, log, busy).await;
    }
    let locked = Block {
        drive: format!("{DRIVES}/Nvme"),
        backing: NOBODY.into(),
        size: 0,
        label: String::new(),
        kind: "crypto_LUKS".into(),
        ignore: false,
    };
    server
        .at(format!("{BLOCKS}/nvme0n1p6").as_str(), locked)
        .await
        .unwrap();
    server
        .at(format!("{BLOCKS}/nvme0n1p6").as_str(), Encrypted)
        .await
        .unwrap();
    udisks
}

struct World {
    root: PathBuf,
    system: Bus,
    session: Bus,
    udisks: Udisks,
}

impl World {
    fn new(name: &str) -> World {
        let root = std::env::temp_dir().join(format!("mars-drives-{name}-{}", process::id()));
        common::remove_dir_if_present(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("runtime/gvfs")).unwrap();
        let system = Bus::start(BusKind::System);
        let session = Bus::start(BusKind::Session);
        let udisks = Udisks::start(&system);
        World {
            root,
            system,
            session,
            udisks,
        }
    }

    fn core(&self, extra: &[&str]) -> Core {
        let mut args = vec!["--modules", "drives"];
        args.extend(extra);
        let path = format!("{}:/usr/bin:/bin", self.bin().display());
        Core::start_with(
            &args,
            &[
                ("DBUS_SYSTEM_BUS_ADDRESS", &self.system.address),
                ("DBUS_SESSION_BUS_ADDRESS", &self.session.address),
                (
                    "XDG_RUNTIME_DIR",
                    self.root.join("runtime").to_str().unwrap(),
                ),
                ("XDG_DATA_HOME", self.root.join("data").to_str().unwrap()),
                ("MARS_PREFIX", self.root.join("prefix").to_str().unwrap()),
                ("XDG_STATE_HOME", self.root.join("state").to_str().unwrap()),
                ("PATH", &path),
            ],
        )
    }

    fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    fn fake_gio(&self) {
        logging_script(
            &self.bin(),
            "gio",
            r#"if [ "$2" = "-u" ]; then rmdir "$3"; exit 0; fi
exit 1
"#,
        );
    }

    fn fake_mount_helper(&self) {
        let shares = self.root.join("runtime/gvfs");
        let answers = self.root.join("answers");
        let helpers = self.root.join("prefix/lib/mars/libexec");
        fs::create_dir_all(&helpers).unwrap();
        let body = format!(
            r#"read -r address
echo "$address" >> {answers}
printf 'question\tIdentity Verification Failed\\nThe identity of “nas” is new.\tLog In Anyway\tCancel Login\n'
read -r choice || exit 1
echo "$choice" >> {answers}
if [ "$choice" = cancel ]; then printf 'failed\tcanceled\tLogin dialog cancelled\n'; exit 1; fi
printf 'password\tuser,password,saving\tme\t\tAuthentication Required\\nEnter password for “photos” on “nas”:\n'
read -r login || exit 1
echo "$login" >> {answers}
mkdir -p "{shares}/{SHARE}"
printf 'mounted\t{shares}/{SHARE}/2024\n'
"#,
            answers = answers.display(),
            shares = shares.display(),
        );
        logging_script(&helpers, "mars-mount", &body);
    }
}

fn asked(core: &Core) -> Value {
    let mut found = Value::Null;
    eventually(LONG_WAIT, || {
        found = snap(&core.socket(), CONNECTING)
            .as_array()
            .unwrap()
            .first()
            .filter(|row| !row["ask"].is_null())
            .cloned()
            .unwrap_or_default();
        !found.is_null()
    });
    found
}

fn connecting_in_background(core: &Core, uri: &str) -> thread::JoinHandle<Result<Value, String>> {
    let mut caller = core.client(Role::Ctl);
    let uri = uri.to_string();
    thread::spawn(move || {
        caller
            .call("drives.connect", json!({"uri": uri, "window": "files-1-1"}))
            .unwrap()
            .map_err(|refused| refused.code)
    })
}

impl Drop for World {
    fn drop(&mut self) {
        common::remove_dir_if_present(&self.root);
    }
}

fn ids(rows: &Value) -> Vec<String> {
    rows.as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| row["id"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn first_published_rows(core: &Core) -> Value {
    let mut follower = core.client(Role::Ui);
    follower.sub(&[LIST]).unwrap().unwrap();
    let published = follower
        .wait_for(
            LONG_WAIT,
            |msg| matches!(msg, FromCore::Snap { topic, ready: None, .. } if topic == LIST),
        )
        .unwrap();
    let FromCore::Snap { data, .. } = published else {
        unreachable!("wait_for matched a Snap");
    };
    data.into_owned()
}

fn rows_once_listed(core: &Core, count: usize) -> Value {
    let mut follower = core.client(Role::Ui);
    follower.sub(&[LIST]).unwrap().unwrap();
    let mut rows = Value::Null;
    eventually(LONG_WAIT, || {
        rows = snap(&core.socket(), LIST);
        rows.as_array().is_some_and(|rows| rows.len() == count)
    });
    rows
}

#[test]
fn lists_drives_and_acts_on_them_through_udisks() {
    let world = World::new("acts");
    let core = world.core(&[]);
    let rows = first_published_rows(&core);
    assert_eq!(ids(&rows), ["mmcblk0p1", "sdb2", "sdb1", "nvme0n1p6"]);
    assert_eq!(rows[0]["name"], "Card model");
    assert_eq!(rows[0]["kind"], "card");
    assert_eq!(
        rows[0]["can"],
        json!({"mount": true, "unmount": false, "eject": true, "power_off": true})
    );
    assert_eq!(rows[2]["path"], "/run/media/me/PHOTOS");
    assert_eq!(rows[3]["locked"], true);

    let mut ctl = core.client(Role::Ctl);
    let mounted = ctl
        .call("drives.mount", json!({"id": "mmcblk0p1"}))
        .unwrap()
        .unwrap();
    assert_eq!(mounted, json!({"path": "/run/media/me/mmcblk0p1"}));
    let locked = ctl
        .call("drives.unmount", json!({"id": "nvme0n1p6"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(locked.code, "locked");
    let missing = ctl
        .call("drives.eject", json!({"id": "sdz9"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(missing.code, "not_found");

    let before = world.udisks.calls().len();
    ctl.call("drives.eject", json!({"id": "sdb1"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        world.udisks.calls().split_off(before),
        [
            "Unmount sdb1 quiet=true",
            "Unmount sdb2 quiet=true",
            "Eject Stick",
            "PowerOff Stick"
        ]
    );

    world.udisks.busy.store(true, Ordering::Relaxed);
    let busy = ctl
        .call("drives.unmount", json!({"id": "sdb2"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(busy.code, "busy");
    assert!(busy.detail.unwrap()["apps"].is_array());
    assert_eq!(world.udisks.calls()[0], "Mount mmcblk0p1 quiet=true");
}

#[test]
fn an_observing_core_reads_only_and_lets_the_bus_go_when_unfollowed() {
    let world = World::new("observes");
    let core = world.core(&["--observe"]);
    let alone = world.udisks.peers();
    let mut ui = core.client(Role::Ui);
    ui.sub(&[LIST]).unwrap().unwrap();
    eventually(LONG_WAIT, || world.udisks.peers() > alone);
    for (verb, args) in [
        ("drives.mount", json!({"id": "mmcblk0p1"})),
        ("drives.unmount", json!({"id": "sdb1"})),
        ("drives.eject", json!({"id": "sdb1"})),
        ("drives.connect", json!({"uri": "smb://nas/photos"})),
        ("drives.disconnect", json!({"path": "/x"})),
    ] {
        let refused = ui.call(verb, args).unwrap().unwrap_err();
        assert_eq!(refused.code, "denied", "{verb}");
    }
    ui.unsub(&[LIST]).unwrap();
    eventually(LONG_WAIT, || world.udisks.peers() == alone);
    assert!(world.udisks.calls().is_empty());
}

#[test]
fn connects_a_share_by_answering_its_questions_with_the_password_on_stdin_only() {
    let world = World::new("shares");
    world.fake_gio();
    world.fake_mount_helper();
    let core = world.core(&[]);
    let mut ctl = core.client(Role::Ctl);

    let connecting = connecting_in_background(&core, "smb://nas/photos/2024");
    let question = asked(&core);
    assert_eq!(question["window"], "files-1-1");
    assert_eq!(question["server"], "nas");
    assert_eq!(question["ask"]["kind"], "question");
    assert_eq!(question["ask"]["title"], "Identity Verification Failed");
    assert_eq!(
        question["ask"]["choices"],
        json!(["Log In Anyway", "Cancel Login"])
    );
    ctl.call("drives.answer", json!({"id": question["id"], "choice": 0}))
        .unwrap()
        .unwrap();

    let login = asked(&core);
    assert_eq!(login["ask"]["kind"], "login");
    let misspelled = json!({"id": login["id"], "password": "x", "remember": "always"});
    let refused = ctl.call("drives.answer", misspelled).unwrap().unwrap_err();
    assert_eq!(refused.code, "bad_request");
    assert_eq!(login["ask"]["asks"], json!(["user", "password"]));
    assert_eq!(
        (&login["ask"]["user"], &login["ask"]["remember"]),
        (&json!("me"), &json!(true))
    );
    let answer = json!({"id": login["id"], "password": "hunter2", "remember": "session"});
    ctl.call("drives.answer", answer).unwrap().unwrap();

    let connected = connecting.join().unwrap().unwrap();
    let share = world.root.join("runtime/gvfs").join(SHARE);
    assert_eq!(connected["path"], share.join("2024").to_str().unwrap());
    assert_eq!(
        fs::read_to_string(world.root.join("answers")).unwrap(),
        "smb://nas/photos/2024\nchoice\t0\nlogin\tme\t\thunter2\tsession\n"
    );
    let helper_calls = calls(&world.root.join("prefix/lib/mars/libexec"));
    assert!(
        helper_calls
            .iter()
            .all(|call| !call.contains("hunter2") && !call.contains("nas"))
    );
    eventually(LONG_WAIT, || snap(&core.socket(), CONNECTING) == json!([]));
    eventually(LONG_WAIT, || {
        snap(&core.socket(), SERVERS)
            == json!([{"id": "smb://nas/photos/2024", "uri": "smb://nas/photos/2024", "server": "nas"}])
    });

    lists_and_disconnects_the_share(
        &core,
        &mut ctl,
        &world.root.join("runtime/gvfs").join(SHARE),
    );
}

fn lists_and_disconnects_the_share(core: &Core, ctl: &mut Client, share: &Path) {
    let rows = rows_once_listed(core, 5);
    let share_row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == SHARE)
        .unwrap();
    assert_eq!(
        (&share_row["name"], &share_row["kind"]),
        (&json!("photos on nas"), &json!("network"))
    );

    ctl.call("drives.disconnect", json!({"path": share}))
        .unwrap()
        .unwrap();
    assert!(!share.exists());
    let outside = ctl
        .call("drives.disconnect", json!({"path": "/home"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(outside.code, "bad_request");
}

#[test]
fn a_canceled_connection_ends_and_is_not_remembered() {
    let world = World::new("cancels");
    world.fake_mount_helper();
    let core = world.core(&[]);
    let mut ctl = core.client(Role::Ctl);
    for refused in [
        json!({"uri": "file:///"}),
        json!({"uri": "sftp://me:pw@box/"}),
    ] {
        let refusal = ctl.call("drives.connect", refused).unwrap().unwrap_err();
        assert_eq!(refusal.code, "bad_request");
    }

    let connecting = connecting_in_background(&core, "sftp://box/srv");
    let question = asked(&core);
    let wrong = json!({"id": question["id"], "password": "x"});
    let refused = ctl.call("drives.answer", wrong).unwrap().unwrap_err();
    assert_eq!(refused.code, "bad_request");
    let elsewhere = json!({"window": "files-1-2"});
    let refused = ctl.call("drives.cancel", elsewhere).unwrap().unwrap_err();
    assert_eq!(refused.code, "not_found");
    ctl.call("drives.cancel", json!({"window": "files-1-1"}))
        .unwrap()
        .unwrap();
    assert_eq!(connecting.join().unwrap().unwrap_err(), "canceled");
    let answers = fs::read_to_string(world.root.join("answers")).unwrap();
    assert!(answers.ends_with("cancel\n"), "{answers}");
    eventually(LONG_WAIT, || snap(&core.socket(), CONNECTING) == json!([]));
    assert_eq!(snap(&core.socket(), SERVERS), json!([]));
}
