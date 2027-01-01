#![expect(
    clippy::used_underscore_binding,
    clippy::needless_pass_by_value,
    clippy::unused_self,
    reason = "the fake BlueZ takes the arguments BlueZ's methods take, by value as zbus hands them over"
)]

use std::collections::BTreeSet;
use std::collections::HashMap;
use std::io::BufRead;
use std::io::BufReader;
use std::os::fd::AsFd;
use std::path::Path;
use std::process::Child;
use std::process::Command;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use futures_lite::StreamExt;
use mars_link_bluetooth::Bluetooth;
use mars_link_bluetooth::HELLO;
use mars_link_bluetooth::HERE;
use mars_link_bluetooth::Options;
use mars_link_bluetooth::PAIR;
use mars_link_bluetooth::STATE;
use mars_link_bluetooth::gatt;
use mars_link_pointer::report::KeyboardReport;
use mars_link_pointer::report::MouseReport;
use mars_link_pointer::report::Report;
use serde_json::json;
use zbus::Connection;
use zbus::MatchRule;
use zbus::MessageStream;
use zbus::interface;
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant;
use zbus::zvariant::ObjectPath;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::OwnedValue;
use zbus::zvariant::Value;

const ADAPTER: &str = "/org/bluez/hci0";
const TAB: &str = "/org/bluez/hci0/dev_AA_AA_AA_AA_AA_01";
const STRANGER: &str = "/org/bluez/hci0/dev_AA_AA_AA_AA_AA_02";
const PRESENCE: &str = "0b5e8d1e-0000-4000-8000-000000000001";
const PASSKEY: u32 = 123_456;
const HANDS_FREE_AG: &str = "0000111f-0000-1000-8000-00805f9b34fb";
const WAIT: Duration = Duration::from_secs(10);

type Interfaces = HashMap<String, HashMap<String, OwnedValue>>;

#[derive(Default)]
struct Seen {
    app: Option<(String, HashMap<OwnedObjectPath, Interfaces>)>,
    adverts: Vec<Vec<String>>,
    agent: Vec<String>,
    removed: Vec<String>,
    removals_to_refuse: usize,
    trusted: Vec<(String, bool)>,
    hushed: Vec<(String, String)>,
    classic_dropped: Vec<String>,
    tethered: bool,
    holder: Option<String>,
    refused: usize,
}

type Shared = Arc<Mutex<Seen>>;

fn seen(shared: &Shared) -> std::sync::MutexGuard<'_, Seen> {
    shared.lock().expect("not poisoned")
}

struct Gatt(Shared);

#[interface(name = "org.bluez.GattManager1")]
impl Gatt {
    async fn register_application(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        application: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<()> {
        let sender = header.sender().expect("a sender").to_string();
        {
            let mut seen = seen(&self.0);
            if seen.holder.is_some() {
                seen.refused += 1;
                return Err(zbus::fdo::Error::Failed(
                    "Failed to create entry in database".into(),
                ));
            }
            seen.holder = Some(sender.clone());
        }
        let reply = connection
            .call_method(
                Some(sender.as_str()),
                application.as_str(),
                Some("org.freedesktop.DBus.ObjectManager"),
                "GetManagedObjects",
                &(),
            )
            .await?;
        let objects: HashMap<OwnedObjectPath, Interfaces> = reply.body().deserialize()?;
        seen(&self.0).app = Some((sender, objects));
        Ok(())
    }

    fn unregister_application(
        &self,
        #[zbus(header)] header: Header<'_>,
        _application: OwnedObjectPath,
    ) {
        let sender = header.sender().expect("a sender").to_string();
        let mut seen = seen(&self.0);
        assert_eq!(seen.holder, Some(sender));
        seen.holder = None;
    }
}

struct Advertising(Shared);

#[interface(name = "org.bluez.LEAdvertisingManager1")]
impl Advertising {
    async fn register_advertisement(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        advert: OwnedObjectPath,
        _options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<()> {
        let sender = header.sender().expect("a sender").to_string();
        let properties = zbus::fdo::PropertiesProxy::builder(connection)
            .destination(sender)?
            .path(advert)?
            .build()
            .await?
            .get_all(zbus::names::InterfaceName::from_static_str_unchecked(
                "org.bluez.LEAdvertisement1",
            ))
            .await?;
        let uuids = properties
            .get("ServiceUUIDs")
            .and_then(|value| Vec::<String>::try_from(value.try_clone().ok()?).ok())
            .unwrap_or_default();
        seen(&self.0).adverts.push(uuids);
        Ok(())
    }

    fn unregister_advertisement(&self, _advert: OwnedObjectPath) {
        seen(&self.0).adverts.push(vec!["off".into()]);
    }
}

struct Agents(Shared);

#[interface(name = "org.bluez.AgentManager1")]
impl Agents {
    fn register_agent(&self, _agent: OwnedObjectPath, capability: String) {
        seen(&self.0).agent.push(format!("register {capability}"));
    }

    fn request_default_agent(&self, _agent: OwnedObjectPath) {
        seen(&self.0).agent.push("default".into());
    }

    fn unregister_agent(&self, _agent: OwnedObjectPath) {
        seen(&self.0).agent.push("unregister".into());
    }
}

struct Adapter(Shared);

#[interface(name = "org.bluez.Adapter1")]
impl Adapter {
    fn remove_device(&self, device: OwnedObjectPath) -> zbus::fdo::Result<()> {
        let mut seen = seen(&self.0);
        if seen.removals_to_refuse > 0 {
            seen.removals_to_refuse -= 1;
            return Err(zbus::fdo::Error::Failed("Not Ready".into()));
        }
        seen.removed.push(device.to_string());
        Ok(())
    }

    #[zbus(property)]
    fn address(&self) -> String {
        "30:00:00:00:00:01".into()
    }

    #[zbus(property)]
    fn alias(&self) -> String {
        "Test Laptop".into()
    }
}

struct Device {
    path: String,
    address: String,
    connected: bool,
    trusted: bool,
    shared: Shared,
}

#[interface(name = "org.bluez.Device1")]
impl Device {
    fn disconnect_profile(&self, uuid: String) {
        seen(&self.shared).hushed.push((self.path.clone(), uuid));
    }

    #[zbus(property)]
    fn trusted(&self) -> bool {
        self.trusted
    }

    #[zbus(property)]
    fn set_trusted(&mut self, trusted: bool) {
        self.trusted = trusted;
        seen(&self.shared)
            .trusted
            .push((self.path.clone(), trusted));
    }

    #[zbus(property)]
    fn address(&self) -> String {
        self.address.clone()
    }

    #[zbus(property)]
    fn connected(&self) -> bool {
        self.connected
    }

    #[zbus(property)]
    fn bonded(&self) -> bool {
        true
    }
}

struct ClassicBearer {
    path: String,
    shared: Shared,
}

#[interface(name = "org.bluez.Bearer.BREDR1")]
impl ClassicBearer {
    fn disconnect(&self) {
        seen(&self.shared).classic_dropped.push(self.path.clone());
    }
}

struct Network(Shared);

#[interface(name = "org.bluez.Network1")]
impl Network {
    #[zbus(property)]
    fn connected(&self) -> bool {
        seen(&self.0).tethered
    }
}

struct Transport;

#[interface(name = "org.bluez.MediaTransport1")]
impl Transport {
    #[zbus(property)]
    fn state(&self) -> String {
        "active".into()
    }
}

struct Bus(Child);

impl Drop for Bus {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

fn private_bus() -> (Bus, String) {
    let mut bus = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("dbus-daemon runs");
    let mut address = String::new();
    BufReader::new(bus.stdout.take().expect("piped"))
        .read_line(&mut address)
        .expect("an address");
    (Bus(bus), address.trim().to_owned())
}

async fn connect(address: &str) -> Connection {
    zbus::connection::Builder::address(address)
        .expect("an address")
        .build()
        .await
        .expect("connected")
}

async fn fake_bluez(address: &str, shared: &Shared) -> Connection {
    zbus::connection::Builder::address(address)
        .expect("an address")
        .name("org.bluez")
        .expect("a name")
        .serve_at("/", zbus::fdo::ObjectManager)
        .expect("served")
        .serve_at("/org/bluez", Agents(Arc::clone(shared)))
        .expect("served")
        .serve_at(ADAPTER, Adapter(Arc::clone(shared)))
        .expect("served")
        .serve_at(ADAPTER, Gatt(Arc::clone(shared)))
        .expect("served")
        .serve_at(ADAPTER, Advertising(Arc::clone(shared)))
        .expect("served")
        .serve_at(
            TAB,
            Device {
                path: TAB.into(),
                address: "AA:AA:AA:AA:AA:01".into(),
                connected: true,
                trusted: true,
                shared: Arc::clone(shared),
            },
        )
        .expect("served")
        .serve_at(
            TAB,
            ClassicBearer {
                path: TAB.into(),
                shared: Arc::clone(shared),
            },
        )
        .expect("served")
        .serve_at(TAB, Network(Arc::clone(shared)))
        .expect("served")
        .serve_at(
            STRANGER,
            Device {
                path: STRANGER.into(),
                address: "AA:AA:AA:AA:AA:02".into(),
                connected: true,
                trusted: true,
                shared: Arc::clone(shared),
            },
        )
        .expect("served")
        .build()
        .await
        .expect("the fake BlueZ is up")
}

async fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = tokio::time::Instant::now() + WAIT;
    loop {
        if let Some(found) = check() {
            return found;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn handle_of(interfaces: &Interfaces) -> Option<u16> {
    interfaces
        .values()
        .find_map(|properties| u16::try_from(properties.get("Handle")?).ok())
}

fn uuid_of(interfaces: &Interfaces) -> Option<String> {
    interfaces
        .values()
        .find_map(|properties| String::try_from(properties.get("UUID")?.try_clone().ok()?).ok())
}

fn path_with_handle(objects: &HashMap<OwnedObjectPath, Interfaces>, handle: u16) -> String {
    objects
        .iter()
        .find(|(_, interfaces)| handle_of(interfaces) == Some(handle))
        .map(|(path, _)| path.to_string())
        .expect("the handle is registered")
}

fn device_options(device: &str) -> HashMap<&'static str, Value<'static>> {
    HashMap::from([(
        "device",
        Value::from(ObjectPath::try_from(device.to_owned()).expect("a path")),
    )])
}

async fn acquire(bluez: &Connection, app: &str, path: &str) -> zvariant::OwnedFd {
    let reply = bluez
        .call_method(
            Some(app),
            path,
            Some("org.bluez.GattCharacteristic1"),
            "AcquireNotify",
            &(device_options(TAB),),
        )
        .await
        .expect("acquired");
    let (fd, mtu): (zvariant::OwnedFd, u16) = reply.body().deserialize().expect("fd and mtu");
    assert!(mtu >= 23);
    fd
}

fn read_report(fd: &zvariant::OwnedFd) -> Vec<u8> {
    let mut buffer = [0u8; 16];
    let read = rustix::io::read(fd.as_fd(), &mut buffer).expect("a report");
    buffer[..read].to_vec()
}

async fn set_connected(bluez: &Connection, path: &str, connected: bool) {
    let device = bluez
        .object_server()
        .interface::<_, Device>(path)
        .await
        .expect("the device");
    device.get_mut().await.connected = connected;
    let emitter = SignalEmitter::new(bluez, path.to_owned()).expect("an emitter");
    device
        .get()
        .await
        .connected_changed(&emitter)
        .await
        .expect("signalled");
}

async fn confirm(caller: &Connection, app: &str, device: &str, passkey: u32) -> bool {
    caller
        .call_method(
            Some(app),
            "/org/mars/Link/bluetooth_agent",
            Some("org.bluez.Agent1"),
            "RequestConfirmation",
            &(ObjectPath::try_from(device).expect("a path"), passkey),
        )
        .await
        .is_ok()
}

struct Rig {
    _bus: Bus,
    address: String,
    shared: Shared,
    bluez: Connection,
    app: String,
    bluetooth: Bluetooth,
    outgoing: tokio::sync::mpsc::UnboundedReceiver<mars_link_bluetooth::Outgoing>,
    state: std::path::PathBuf,
    mouse: String,
    keyboard: String,
    claim: String,
}

fn state_folder(of: &str) -> std::path::PathBuf {
    let state = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("mars-link-bt-test-{of}-{}", std::process::id()));
    std::fs::create_dir_all(&state).expect("a state folder");
    state
}

struct Person {
    name: String,
    bluetooth: Bluetooth,
    _outgoing: tokio::sync::mpsc::UnboundedReceiver<mars_link_bluetooth::Outgoing>,
    state: std::path::PathBuf,
}

async fn person(address: &str, of: &str) -> Person {
    let system = connect(address).await;
    let name = system.unique_name().expect("a name").to_string();
    let state = state_folder(of);
    let options = Options {
        state_path: state.join("bluetooth.json"),
        presence: PRESENCE.into(),
    };
    let (bluetooth, outgoing) = Bluetooth::start(system, options).await.expect("started");
    Person {
        name,
        bluetooth,
        _outgoing: outgoing,
        state,
    }
}

async fn holds(shared: &Shared, person: &Person) {
    until("the person in front is registered", || {
        let registered = seen(shared).holder.as_ref() == Some(&person.name);
        (registered && person.bluetooth.hello("tab", false).is_some()).then_some(())
    })
    .await;
}

async fn rig_in(folder: &str) -> Rig {
    let (bus, address) = private_bus();
    let shared = Shared::default();
    let bluez = fake_bluez(&address, &shared).await;
    let system = connect(&address).await;
    let app = system.unique_name().expect("a name").to_string();
    let state = state_folder(folder);
    let options = Options {
        state_path: state.join("bluetooth.json"),
        presence: PRESENCE.into(),
    };
    let (bluetooth, outgoing) = Bluetooth::start(system, options).await.expect("started");
    bluetooth.take_up();
    let count = until("the app is registered", || {
        seen(&shared).app.as_ref().map(|(_, objects)| objects.len())
    })
    .await;
    assert_eq!(count, 12);
    let objects = seen(&shared).app.take().expect("registered").1;
    let services: BTreeSet<u16> = objects
        .values()
        .filter(|interfaces| interfaces.contains_key("org.bluez.GattService1"))
        .filter_map(handle_of)
        .collect();
    assert_eq!(services, BTreeSet::from([0x8000, 0x8010, 0x8020]));
    let notify_acquired: BTreeSet<u16> = objects
        .values()
        .filter(|interfaces| {
            interfaces
                .values()
                .any(|properties| properties.contains_key("NotifyAcquired"))
        })
        .filter_map(handle_of)
        .collect();
    assert_eq!(notify_acquired, BTreeSet::from([0x8008, 0x800c]));
    let claim = path_with_handle(&objects, 0x8022);
    let claim_uuid = objects
        .iter()
        .find(|(path, _)| path.as_str() == claim)
        .and_then(|(_, interfaces)| uuid_of(interfaces));
    assert_eq!(claim_uuid.as_deref(), Some(gatt::CLAIM_UUID));
    Rig {
        _bus: bus,
        address,
        shared,
        bluez,
        app,
        bluetooth,
        outgoing,
        state,
        mouse: path_with_handle(&objects, 0x8008),
        keyboard: path_with_handle(&objects, 0x800c),
        claim,
    }
}

async fn write_claim(rig: &Rig, token: Vec<u8>) -> bool {
    rig.bluez
        .call_method(
            Some(rig.app.as_str()),
            rig.claim.as_str(),
            Some("org.bluez.GattCharacteristic1"),
            "WriteValue",
            &(token, device_options(TAB)),
        )
        .await
        .is_ok()
}

async fn claim_the_tab(rig: &mut Rig) {
    let hello = until("the adapter is known", || rig.bluetooth.hello("tab", false)).await;
    rig.bluetooth
        .linked(BTreeSet::from(["tab".to_owned(), "phone".to_owned()]));
    let greeted = rig.outgoing.recv().await.expect("a hello out");
    assert_eq!((greeted.device.as_str(), greeted.kind), ("phone", HELLO));
    assert!(rig.outgoing.try_recv().is_err());
    assert_eq!(hello["address"], "30:00:00:00:00:01");
    assert_eq!(hello["alias"], "Test Laptop");
    assert_eq!(hello["bonded"], false);
    let hex = hello["token"].as_str().expect("hex").to_owned();
    let token: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
        .collect();
    assert!(!write_claim(rig, vec![0u8; 16]).await);
    assert!(write_claim(rig, token).await);
    rig.bluetooth
        .linked(BTreeSet::from(["tab".to_owned(), "phone".to_owned()]));
    let held = rig.outgoing.recv().await.expect("a hello after the claim");
    assert_eq!((held.device.as_str(), held.kind), ("tab", HELLO));
    assert_eq!(held.body["bonded"], true);
    assert!(
        rig.bluetooth
            .on_packet("tab", STATE, &json!({ "input": true }))
    );
}

fn last_trust(rig: &Rig) -> Option<bool> {
    let seen = seen(&rig.shared);
    assert!(seen.trusted.iter().all(|(path, _)| path == TAB));
    seen.trusted.last().map(|(_, trusted)| *trusted)
}

async fn sound_plays_here_only_when_allowed(rig: &Rig) {
    until("the claimed tab is untrusted", || {
        (last_trust(rig) == Some(false)).then_some(())
    })
    .await;
    assert!(!rig.bluetooth.allow_sound("phone", true));
    assert!(rig.bluetooth.allow_sound("tab", true));
    assert_eq!(rig.bluetooth.sound(), BTreeSet::from(["tab".to_owned()]));
    until("the allowed tab is trusted", || {
        (last_trust(rig) == Some(true)).then_some(())
    })
    .await;
    assert!(rig.bluetooth.allow_sound("tab", false));
    until("the refused tab is untrusted again", || {
        (last_trust(rig) == Some(false)).then_some(())
    })
    .await;
    let transport = format!("{TAB}/sep1/fd0");
    rig.bluez
        .object_server()
        .at(transport.as_str(), Transport)
        .await
        .expect("served");
    until("its classic link is dropped", || {
        let seen = seen(&rig.shared);
        seen.classic_dropped
            .iter()
            .any(|path| path == TAB)
            .then_some(())
    })
    .await;
    assert!(seen(&rig.shared).hushed.is_empty());
    rig.bluez
        .object_server()
        .remove::<Transport, _>(transport.as_str())
        .await
        .expect("removed");
}

async fn a_hands_free_link_is_dropped_without_taking_more_than_it_may(rig: &Rig) {
    let tab = "AA:AA:AA:AA:AA:01";
    let drops = || seen(&rig.shared).classic_dropped.len();
    let hushed = || std::mem::take(&mut seen(&rig.shared).hushed);
    let before = drops();
    rig.bluetooth
        .disconnect_hands_free(tab, true)
        .await
        .expect("dropped");
    assert_eq!(drops(), before + 1);
    assert!(hushed().is_empty());

    seen(&rig.shared).tethered = true;
    rig.bluetooth
        .disconnect_hands_free(tab, false)
        .await
        .expect("left alone");
    assert!(hushed().is_empty());
    rig.bluetooth
        .disconnect_hands_free(tab, true)
        .await
        .expect("dropped");
    assert_eq!(drops(), before + 1);
    assert_eq!(hushed(), [(TAB.to_owned(), HANDS_FREE_AG.to_owned())]);
    seen(&rig.shared).tethered = false;

    assert!(rig.bluetooth.allow_sound("tab", true));
    until("the allowed tab is trusted again", || {
        (last_trust(rig) == Some(true)).then_some(())
    })
    .await;
    rig.bluetooth
        .disconnect_hands_free(tab, false)
        .await
        .expect("left alone");
    assert!(hushed().is_empty());
    rig.bluetooth
        .disconnect_hands_free(tab, true)
        .await
        .expect("dropped");
    assert_eq!(drops(), before + 1);
    assert_eq!(hushed(), [(TAB.to_owned(), HANDS_FREE_AG.to_owned())]);
    assert!(rig.bluetooth.allow_sound("tab", false));
    until("the refused tab is untrusted once more", || {
        (last_trust(rig) == Some(false)).then_some(())
    })
    .await;
}

fn mouse_move() -> Report {
    Report::Mouse(MouseReport {
        dx: 5,
        dy: -3,
        ..MouseReport::default()
    })
}

fn key_a() -> Report {
    Report::Keyboard(KeyboardReport {
        modifiers: 0,
        keys: [0x04, 0, 0, 0, 0, 0],
    })
}

async fn reachable_becomes(rig: &Rig, wanted: bool) {
    let mut reachable = rig.bluetooth.reachable();
    tokio::time::timeout(
        WAIT,
        reachable.wait_for(|set| set.contains("tab") == wanted),
    )
    .await
    .expect("in time")
    .expect("still watching");
}

async fn reports_go_to_its_sockets_until_one_hangs_up(rig: &Rig) {
    let port = rig.bluetooth.port();
    let mouse_fd = acquire(&rig.bluez, &rig.app, &rig.mouse).await;
    assert!(rig.bluetooth.reachable().borrow().is_empty());
    let keyboard_fd = acquire(&rig.bluez, &rig.app, &rig.keyboard).await;
    reachable_becomes(rig, true).await;
    assert!(port.send("tab", &mouse_move()));
    assert_eq!(read_report(&mouse_fd), mouse_move().bytes());
    assert!(port.send("tab", &key_a()));
    assert_eq!(read_report(&keyboard_fd), key_a().bytes());
    assert!(!port.send("phone", &mouse_move()));

    drop(keyboard_fd);
    reachable_becomes(rig, false).await;
    assert!(!port.send("tab", &key_a()));

    set_connected(&rig.bluez, TAB, false).await;
    drop(mouse_fd);
    set_connected(&rig.bluez, TAB, true).await;
}

async fn a_remembered_mouse_is_reached_by_broadcast(rig: &Rig) {
    let port = rig.bluetooth.port();
    let _keyboard = acquire(&rig.bluez, &rig.app, &rig.keyboard).await;
    reachable_becomes(rig, true).await;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(rig.app.as_str())
        .expect("a sender")
        .path(rig.mouse.as_str())
        .expect("a path")
        .member("PropertiesChanged")
        .expect("a member")
        .build();
    let mut values = MessageStream::for_match_rule(rule, &rig.bluez, None)
        .await
        .expect("watching values");
    assert!(port.send("tab", &mouse_move()));
    let changed = tokio::time::timeout(WAIT, values.next())
        .await
        .expect("in time")
        .expect("a signal")
        .expect("a message");
    let (_, changed, _): (String, HashMap<String, OwnedValue>, Vec<String>) =
        changed.body().deserialize().expect("properties");
    let value = Vec::<u8>::try_from(changed["Value"].try_clone().expect("plain")).expect("bytes");
    assert_eq!(value, mouse_move().bytes());
}

async fn the_agent_confirms_only_the_asked_pairing(rig: &Rig) {
    assert!(!confirm(&rig.bluez, &rig.app, STRANGER, PASSKEY).await);
    assert!(
        rig.bluetooth
            .on_packet("tab", STATE, &json!({ "bonded": false, "input": true }))
    );
    assert!(rig.bluetooth.on_packet("tab", PAIR, &json!({})));
    until("the agent and the pairing advert", || {
        let seen = seen(&rig.shared);
        let agent = seen.agent == ["register DisplayYesNo", "default"];
        let advert = seen.adverts.last() == Some(&vec![PRESENCE.to_owned()]);
        (agent && advert).then_some(())
    })
    .await;
    assert!(
        rig.bluetooth
            .on_packet("tab", PAIR, &json!({ "passkey": PASSKEY }))
    );
    let impostor = connect(&rig.address).await;
    assert!(!confirm(&impostor, &rig.app, STRANGER, PASSKEY).await);
    assert!(!confirm(&rig.bluez, &rig.app, STRANGER, 654_321).await);
    assert!(confirm(&rig.bluez, &rig.app, STRANGER, PASSKEY).await);
    assert!(!confirm(&rig.bluez, &rig.app, STRANGER, PASSKEY).await);
}

#[tokio::test(flavor = "current_thread")]
async fn bluetooth_reports_reach_only_the_device_that_subscribed_and_claimed() {
    let mut rig = rig_in("one").await;
    claim_the_tab(&mut rig).await;
    sound_plays_here_only_when_allowed(&rig).await;
    a_hands_free_link_is_dropped_without_taking_more_than_it_may(&rig).await;
    reports_go_to_its_sockets_until_one_hangs_up(&rig).await;
    a_remembered_mouse_is_reached_by_broadcast(&rig).await;

    rig.bluetooth.port().here("tab", true);
    let told = rig.outgoing.recv().await.expect("a packet out");
    assert_eq!((told.device.as_str(), told.kind), ("tab", HERE));
    assert_eq!(told.body, json!({ "here": true }));

    the_agent_confirms_only_the_asked_pairing(&rig).await;

    rig.bluetooth.forget("tab");
    the_tabs_bond_is_removed(&rig).await;
    assert!(rig.bluetooth.reachable().borrow().is_empty());
    std::fs::remove_dir_all(&rig.state).ok();
}

async fn the_tabs_bond_is_removed(rig: &Rig) {
    until("the forgotten bond is removed", || {
        let removed = seen(&rig.shared).removed.contains(&TAB.to_owned());
        removed.then_some(())
    })
    .await;
}

#[tokio::test(flavor = "current_thread")]
async fn a_bond_bluez_refuses_to_remove_is_removed_at_a_later_try() {
    let mut rig = rig_in("refused").await;
    claim_the_tab(&mut rig).await;
    seen(&rig.shared).removals_to_refuse = 1;
    rig.bluetooth.forget("tab");
    the_tabs_bond_is_removed(&rig).await;
    assert_eq!(seen(&rig.shared).removals_to_refuse, 0);
    std::fs::remove_dir_all(&rig.state).ok();
}

#[tokio::test(flavor = "current_thread")]
async fn a_device_forgotten_out_of_turn_loses_its_bond_at_the_next_turn() {
    let mut rig = rig_in("out-of-turn").await;
    claim_the_tab(&mut rig).await;
    rig.bluetooth.let_go().await;
    rig.bluetooth.forget("tab");
    rig.bluetooth.take_up();
    the_tabs_bond_is_removed(&rig).await;
    std::fs::remove_dir_all(&rig.state).ok();
}

#[tokio::test(flavor = "current_thread")]
async fn only_the_person_in_front_is_registered_and_the_next_is_never_refused() {
    let (_bus, address) = private_bus();
    let shared = Shared::default();
    let _bluez = fake_bluez(&address, &shared).await;
    let alice = person(&address, "alice").await;
    let bob = person(&address, "bob").await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(seen(&shared).holder, None);
    assert_eq!(bob.bluetooth.hello("tab", false), None);

    alice.bluetooth.take_up();
    holds(&shared, &alice).await;
    assert!(alice.bluetooth.on_packet("tab", PAIR, &json!({})));
    until("the pairing agent and advert are on", || {
        let seen = seen(&shared);
        let agent = seen.agent.last().map(String::as_str) == Some("default");
        let advert = seen.adverts.last() == Some(&vec![PRESENCE.to_owned()]);
        (agent && advert).then_some(())
    })
    .await;
    for _ in 0..3 {
        alice.bluetooth.let_go().await;
        {
            let seen = seen(&shared);
            assert_eq!(seen.holder, None);
            assert_eq!(seen.agent.last().map(String::as_str), Some("unregister"));
            assert_eq!(seen.adverts.last(), Some(&vec!["off".to_owned()]));
        }
        assert_eq!(alice.bluetooth.hello("tab", false), None);
        bob.bluetooth.take_up();
        holds(&shared, &bob).await;

        bob.bluetooth.let_go().await;
        assert_eq!(seen(&shared).holder, None);
        alice.bluetooth.take_up();
        holds(&shared, &alice).await;
    }
    assert_eq!(seen(&shared).refused, 0);
    std::fs::remove_dir_all(&alice.state).ok();
    std::fs::remove_dir_all(&bob.state).ok();
}

#[tokio::test(flavor = "current_thread")]
async fn letting_go_without_holding_anything_ends_at_once() {
    let (_bus, address) = private_bus();
    let alice = person(&address, "idle").await;
    tokio::time::timeout(Duration::from_secs(1), alice.bluetooth.let_go())
        .await
        .expect("at once");
    alice.bluetooth.take_up();
    tokio::time::timeout(Duration::from_secs(1), alice.bluetooth.let_go())
        .await
        .expect("at once with no BlueZ running");
    std::fs::remove_dir_all(&alice.state).ok();
}
