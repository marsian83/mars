#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use common::{Bus, BusKind, Core, calls, eventually, game::Desk, logging_script, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use zbus::Connection;
use zbus::zvariant::{OwnedValue, Value as BusValue};

const SOON: Duration = Duration::from_secs(5);
const A_SHARE_IS_OVER_WITHIN: Duration = Duration::from_secs(12);
const LONG_ENOUGH_TO_RING: Duration = Duration::from_millis(600);
const INBOX: &str = "/org/mars/Inbox";
const PHONE: &str = "Phone";
const CHAT: &str = "WhatsApp";
const PHONE_CALLS: &str = "inbox/phone";
const RING: &str = "phone-incoming-call";
const SHARE_STARTS: &str = "marscapture>>start,1,Meet,monitor,DP-1";
const SHARE_ENDS: &str = "marscapture>>stop,1";
const MARS_SOUNDS: &str = include_str!("../../../../../theme/sounds/mars-belen.toml");

type Call = Vec<(&'static str, BusValue<'static>)>;

struct Service {
    call: Call,
}

#[zbus::interface(name = "org.mars.Inbox1")]
#[expect(clippy::unused_self, reason = "zbus serves a fake through &self")]
impl Service {
    #[zbus(property)]
    fn state(&self) -> String {
        "connected".into()
    }
    #[zbus(property)]
    fn unread(&self) -> u32 {
        0
    }
    #[zbus(property)]
    fn account(&self) -> String {
        "Alice's phone".into()
    }
    #[zbus(property)]
    fn chats(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn call(&self) -> HashMap<String, OwnedValue> {
        self.call
            .iter()
            .map(|(name, value)| ((*name).to_string(), value.try_to_owned().unwrap()))
            .collect()
    }
}

fn phone_call(id: &'static str, state: &'static str) -> Call {
    vec![
        ("id", id.into()),
        ("state", state.into()),
        ("name", "Bob".into()),
        ("line", "+1 555 0100".into()),
        ("picture", "/bob.png".into()),
        ("phone", true.into()),
        ("answer", (state == "ringing").into()),
        ("hang_up", true.into()),
    ]
}

fn chat_call(id: &'static str, state: &'static str) -> Call {
    vec![
        ("id", id.into()),
        ("state", state.into()),
        ("name", "Charlie".into()),
    ]
}

struct Home {
    core: Core,
    ctl: Client,
    desk: Desk,
    bin: PathBuf,
    services: HashMap<&'static str, Connection>,
    bus: Bus,
    runtime: Runtime,
}

impl Home {
    fn new(name: &str) -> Home {
        let desk = Desk::new(name);
        let bus = Bus::start(BusKind::Session);
        let bin = desk.root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        logging_script(&bin, "pw-play", "sleep 30");
        let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
        let prefix = desk.root.join("prefix");
        let sounds = prefix.join("share/mars/theme/sounds");
        fs::create_dir_all(&sounds).unwrap();
        fs::write(sounds.join("mars-belen.toml"), MARS_SOUNDS).unwrap();
        let state = desk.root.join("state");
        let core = desk.core(
            "capture,record,notify,sounds,inbox",
            &["--allow", "sounds"],
            &[
                ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
                ("MARS_PREFIX", prefix.to_str().unwrap()),
                ("MARS_RECORD_DIR", desk.root.to_str().unwrap()),
                ("XDG_STATE_HOME", state.to_str().unwrap()),
                ("PATH", path.as_str()),
            ],
        );
        eventually(SOON, || snap(&core.socket(), "notify")["server"] == "owned");
        let ctl = core.client(Role::Ctl);
        Home {
            core,
            ctl,
            desk,
            bin,
            services: HashMap::new(),
            bus,
            runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap(),
        }
    }

    fn says(&mut self, verb: &str, args: Value) {
        self.ctl.call(verb, args).unwrap().unwrap();
    }

    fn has(&mut self, service: &'static str, call: Call) {
        if let Some(served) = self.services.get(service) {
            self.runtime.block_on(async {
                let interface = served
                    .object_server()
                    .interface::<_, Service>(INBOX)
                    .await
                    .unwrap();
                let mut service = interface.get_mut().await;
                service.call = call;
                service
                    .call_changed(interface.signal_emitter())
                    .await
                    .unwrap();
            });
            return;
        }
        let served = self.runtime.block_on(async {
            zbus::connection::Builder::address(self.bus.address.as_str())
                .unwrap()
                .name(format!("org.mars.Inbox.{service}"))
                .unwrap()
                .serve_at(INBOX, Service { call })
                .unwrap()
                .build()
                .await
                .unwrap()
        });
        self.services.insert(service, served);
    }

    fn card(&self) -> Value {
        snap(&self.core.socket(), "inbox.call")
    }

    fn rings(&self) -> usize {
        calls(&self.bin)
            .iter()
            .filter(|call| call.starts_with("pw-play"))
            .count()
    }
}

#[test]
fn a_call_held_back_leaves_the_card_to_the_call_you_are_in() {
    let mut home = Home::new("in-a-call");
    home.says("notify.dnd", json!({"on": true}));
    home.has(PHONE, phone_call("mine", "active"));
    eventually(SOON, || home.card()["id"] == "mine");
    home.has(CHAT, chat_call("other", "ringing"));
    thread::sleep(LONG_ENOUGH_TO_RING);
    let card = home.card();
    assert_eq!(card["id"], "mine");
    assert_ne!(card["quiet"], true);
    assert_eq!(home.rings(), 0);
}

#[test]
fn a_call_that_may_ring_is_not_hidden_by_one_that_may_not() {
    let mut home = Home::new("two-ring");
    home.says("notify.app", json!({"key": PHONE_CALLS, "in_quiet": true}));
    home.says("notify.dnd", json!({"on": true}));
    home.has(CHAT, chat_call("held", "ringing"));
    eventually(SOON, || home.card()["id"] == "held");
    home.has(PHONE, phone_call("allowed", "ringing"));
    eventually(SOON, || home.card()["id"] == "allowed");
    assert_ne!(home.card()["quiet"], true);
    eventually(SOON, || home.rings() == 1);
}

#[test]
fn while_others_see_the_screen_a_call_says_nobodys_name() {
    let mut home = Home::new("shared");
    home.has(PHONE, phone_call("mine", "active"));
    eventually(SOON, || home.card()["name"] == "Bob");
    home.desk.hypr_says(SHARE_STARTS);
    eventually(SOON, || home.card()["name"] == PHONE);
    let shown = home.card().to_string();
    for private in ["Bob", "bob", "555", "Alice"] {
        assert!(!shown.contains(private), "{private} in {shown}");
    }
    assert_eq!(home.card()["hang_up"], true, "its buttons stay");
    home.desk.hypr_says(SHARE_ENDS);
    eventually(A_SHARE_IS_OVER_WITHIN, || home.card()["name"] == "Bob");
}

#[test]
fn a_held_call_answered_on_the_phone_stays_quiet() {
    let mut home = Home::new("elsewhere");
    home.says("notify.dnd", json!({"on": true}));
    home.has(PHONE, phone_call("held", "ringing"));
    eventually(SOON, || home.card()["quiet"] == true);
    home.has(PHONE, phone_call("held", "active"));
    eventually(SOON, || home.card()["state"] == "active");
    assert_eq!(home.card()["quiet"], true);
    let mut here = phone_call("held", "active");
    here.push(("here", true.into()));
    home.has(PHONE, here);
    eventually(SOON, || home.card()["quiet"].is_null());
}

#[test]
fn a_call_in_a_muted_chat_shows_without_a_ring() {
    let mut home = Home::new("muted-chat");
    let mut call = chat_call("muted", "ringing");
    call.push(("silent", true.into()));
    home.has(CHAT, call);
    eventually(SOON, || home.card()["id"] == "muted");
    thread::sleep(LONG_ENOUGH_TO_RING);
    assert_eq!(home.rings(), 0);
    home.has(CHAT, chat_call("other", "ringing"));
    eventually(SOON, || home.rings() == 1);
}

#[test]
fn two_calls_ring_once_and_a_restarted_core_rings_on() {
    let mut home = Home::new("two-calls");
    home.has(CHAT, chat_call("one", "ringing"));
    home.has(PHONE, phone_call("two", "ringing"));
    eventually(SOON, || home.rings() == 1);
    thread::sleep(LONG_ENOUGH_TO_RING);
    assert_eq!(home.rings(), 1);
    home.core.restart();
    eventually(SOON, || home.rings() == 2);
}

#[test]
fn a_ring_turned_off_in_sounds_stays_silent() {
    let mut home = Home::new("no-ring");
    home.says("sounds.pick", json!({"event": RING, "id": "none"}));
    home.has(CHAT, chat_call("one", "ringing"));
    eventually(SOON, || home.card()["id"] == "one");
    thread::sleep(LONG_ENOUGH_TO_RING);
    assert_eq!(home.rings(), 0);
}
