#![expect(
    clippy::used_underscore_binding,
    reason = "zbus's interface macro passes on the fake's arguments it ignores"
)]

use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use serde_json::Value;

use super::{Bus, BusKind, Core, die_with_parent, eventually, remove_dir_if_present};

const PUMP_EVERY: Duration = Duration::from_millis(200);
const MONITOR_SETTLE: Duration = Duration::from_millis(200);

pub const DEMO: StandIn = StandIn {
    script: "fake_inbox.py",
    name: "org.mars.Inbox.Demo",
};
pub const SLACK: StandIn = StandIn {
    script: "fake_slack.py",
    name: "org.mars.Inbox.Slack",
};

#[derive(Clone, Copy)]
pub struct StandIn {
    script: &'static str,
    name: &'static str,
}

impl Bus {
    #[must_use]
    pub fn demo(&self) -> Child {
        self.stand_in(DEMO)
    }

    #[must_use]
    pub fn stand_in(&self, stand_in: StandIn) -> Child {
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/standins")
            .join(stand_in.script);
        let mut cmd = Command::new("python3");
        cmd.arg("-I")
            .arg(script)
            .env("DBUS_SESSION_BUS_ADDRESS", &self.address)
            .env("XDG_RUNTIME_DIR", &self.dir);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        die_with_parent(&mut cmd);
        cmd.spawn().expect("python3 runs the stand-in daemon")
    }
}

#[derive(Clone, Debug)]
pub struct MethodCall {
    pub sender: String,
    pub member: String,
    pub args: String,
}

pub type Calls = Arc<Mutex<Vec<MethodCall>>>;

pub async fn monitor(address: &str, calls: Calls) -> zbus::Connection {
    let conn = zbus::connection::Builder::address(address)
        .unwrap()
        .build()
        .await
        .unwrap();
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::MethodCall)
        .build();
    zbus::fdo::MonitoringProxy::new(&conn)
        .await
        .unwrap()
        .become_monitor(&[rule], 0)
        .await
        .unwrap();
    let mut stream = zbus::MessageStream::from(&conn);
    tokio::spawn(async move {
        while let Some(Ok(m)) = stream.next().await {
            let h = m.header();
            if h.message_type() == zbus::message::Type::MethodCall
                && h.destination()
                    .is_some_and(|d| d.as_str().starts_with("org.mars.Inbox."))
            {
                let args = m
                    .body()
                    .deserialize::<zbus::zvariant::Structure<'_>>()
                    .map(|body| body.to_string())
                    .unwrap_or_default();
                calls.lock().unwrap().push(MethodCall {
                    sender: h.sender().map(ToString::to_string).unwrap_or_default(),
                    member: h.member().map(ToString::to_string).unwrap_or_default(),
                    args,
                });
            }
        }
    });
    conn
}

pub struct Follow {
    pub client: Client,
    mirror: Mirror,
}

impl Follow {
    #[must_use]
    pub fn new(core: &Core, role: Role, topics: &[&str]) -> Follow {
        let mut client = core.client(role);
        client.sub(topics).unwrap().unwrap();
        Follow {
            client,
            mirror: Mirror::new(),
        }
    }

    #[must_use]
    pub fn get(&self, topic: &str) -> Value {
        self.mirror.get(topic).cloned().unwrap_or(Value::Null)
    }

    pub fn until(&mut self, secs: u64, what: &str, mut f: impl FnMut(&Follow) -> bool) {
        let end = Instant::now() + Duration::from_secs(secs);
        while !f(self) {
            let left = end.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "{what}: not within {secs} s");
            if let Some(msg) = self.client.recv_timeout(left.min(PUMP_EVERY)).unwrap() {
                self.mirror.apply(&msg).ok();
            }
        }
    }

    #[must_use]
    pub fn ids(&self, topic: &str) -> Vec<String> {
        self.get(topic)
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|r| r["id"].as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[must_use]
    pub fn row(&self, topic: &str, id: &str) -> Value {
        self.get(topic)
            .as_array()
            .and_then(|a| a.iter().find(|r| r["id"] == id).cloned())
            .unwrap_or(Value::Null)
    }
}

pub fn wait_for_demo(rt: &tokio::runtime::Runtime, driver: &zbus::Connection) {
    wait_for(rt, driver, DEMO);
}

fn wait_for(rt: &tokio::runtime::Runtime, driver: &zbus::Connection, stand_in: StandIn) {
    eventually(Duration::from_secs(10), || {
        rt.block_on(async {
            let dbus = zbus::fdo::DBusProxy::new(driver).await.unwrap();
            dbus.list_names()
                .await
                .unwrap()
                .iter()
                .any(|n| n.as_str() == stand_in.name)
        })
    });
}

pub struct Setup {
    pub bus: Bus,
    demo: Child,
    stand_in: StandIn,
    pub rt: tokio::runtime::Runtime,
    calls: Calls,
    _monitor: zbus::Connection,
    pub driver: zbus::Connection,
}

impl Setup {
    #[must_use]
    pub fn start() -> Setup {
        Setup::with(DEMO)
    }

    #[must_use]
    pub fn with(stand_in: StandIn) -> Setup {
        let bus = Bus::start(BusKind::Session);
        let demo = bus.stand_in(stand_in);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let calls: Calls = Arc::default();
        let monitor = rt.block_on(monitor(&bus.address, Arc::clone(&calls)));
        let driver = rt
            .block_on(
                zbus::connection::Builder::address(bus.address.as_str())
                    .unwrap()
                    .build(),
            )
            .unwrap();
        wait_for(&rt, &driver, stand_in);
        Setup {
            bus,
            demo,
            stand_in,
            rt,
            calls,
            _monitor: monitor,
            driver,
        }
    }

    pub fn demo_does(&self, what: &str) {
        self.rt
            .block_on(self.driver.call_method(
                Some(self.stand_in.name),
                "/org/mars/Inbox",
                Some("org.mars.Inbox1"),
                "Demo",
                &(what,),
            ))
            .unwrap();
    }

    #[must_use]
    pub fn calls(&self) -> Vec<MethodCall> {
        self.calls.lock().unwrap().clone()
    }

    pub fn stop_demo_and_take_calls(&mut self) -> Vec<MethodCall> {
        self.demo.kill().ok();
        self.demo.wait().ok();
        std::thread::sleep(MONITOR_SETTLE);
        self.calls.lock().unwrap().clone()
    }
}

pub struct Home {
    pub dir: PathBuf,
}

impl Home {
    #[must_use]
    pub fn new(tag: &str) -> Home {
        let dir =
            std::env::temp_dir().join(format!("mars-core-slack-{tag}-{}", std::process::id()));
        remove_dir_if_present(&dir);
        fs::create_dir_all(dir.join("prefix/bin")).unwrap();
        fs::write(dir.join("prefix/bin/mars-inbox"), "").unwrap();
        Home { dir }
    }

    #[must_use]
    pub fn core(&self, setup: &Setup, observing: bool) -> Core {
        self.core_of(setup, "inbox", observing)
    }

    #[must_use]
    pub fn core_of(&self, setup: &Setup, modules: &str, observing: bool) -> Core {
        let mut args = vec!["--modules", modules];
        if observing {
            args.push("--observe");
        }
        let state = self.dir.join(".local/state");
        let prefix = self.dir.join("prefix");
        Core::start_with(
            &args,
            &[
                ("DBUS_SESSION_BUS_ADDRESS", setup.bus.address.as_str()),
                ("HOME", self.dir.to_str().unwrap()),
                ("MARS_PREFIX", prefix.to_str().unwrap()),
                ("XDG_STATE_HOME", state.to_str().unwrap()),
            ],
        )
    }

    #[must_use]
    pub fn saved_inbox(&self) -> Value {
        fs::read_to_string(self.dir.join(".local/state/mars/inbox.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or(Value::Null)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        remove_dir_if_present(&self.dir);
    }
}

pub struct WhatsApp {
    muted: Vec<String>,
    seen: Vec<String>,
}

fn dict(
    pairs: &[(&str, zbus::zvariant::Value<'_>)],
) -> std::collections::HashMap<String, zbus::zvariant::OwnedValue> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.try_to_owned().unwrap()))
        .collect()
}

#[zbus::interface(name = "org.mars.Inbox1")]
impl WhatsApp {
    #[expect(clippy::unused_self, reason = "zbus's interface methods take &self")]
    fn list_chats(
        &self,
        _limit: u32,
        _search: &str,
    ) -> Vec<std::collections::HashMap<String, zbus::zvariant::OwnedValue>> {
        Vec::new()
    }
    fn list_messages(
        &self,
        chat: &str,
        _before: i64,
        _limit: u32,
    ) -> Vec<std::collections::HashMap<String, zbus::zvariant::OwnedValue>> {
        if chat != "status@broadcast" {
            return Vec::new();
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let now = i64::try_from(now).unwrap();
        let post = |id: &str, sender: &str, me: bool, ago: i64, status: u32| {
            let status = if self.seen.iter().any(|seen| seen == id) {
                3
            } else {
                status
            };
            dict(&[
                ("id", id.into()),
                ("sender", sender.into()),
                ("name", "".into()),
                ("me", me.into()),
                ("ts", (now - ago).into()),
                ("kind", "text".into()),
                ("text", "made up".into()),
                ("status", status.into()),
            ])
        };
        vec![
            post("p1", "bo@x", false, 600, 1),
            post("p2", "alice@x", false, 300, 1),
            post("p3", "", true, 100, 3),
            post("p0", "alice@x", false, 90000, 1),
        ]
    }
    fn muted_statuses(&self) -> Vec<String> {
        self.muted.clone()
    }
    fn mute_status(&mut self, sender: &str, muted: bool) {
        self.muted.retain(|m| m != sender);
        if muted {
            self.muted.push(sender.into());
        }
    }
    fn view_status(&mut self, id: &str) {
        self.seen.push(id.into());
    }
    #[expect(clippy::unused_self, reason = "zbus's interface methods take &self")]
    fn get_chat(
        &self,
        chat: &str,
    ) -> std::collections::HashMap<String, zbus::zvariant::OwnedValue> {
        dict(&[
            ("id", chat.into()),
            (
                "name",
                if chat == "alice@x" { "Alice S." } else { "" }.into(),
            ),
            ("picture", "".into()),
        ])
    }
    #[zbus(property)]
    #[expect(clippy::unused_self, reason = "zbus's interface methods take &self")]
    fn state(&self) -> String {
        "connected".into()
    }
}

pub async fn whatsapp(address: &str) -> zbus::Connection {
    zbus::connection::Builder::address(address)
        .unwrap()
        .name("org.mars.Inbox.WhatsApp")
        .unwrap()
        .serve_at(
            "/org/mars/Inbox",
            WhatsApp {
                muted: vec!["bo@x".into()],
                seen: Vec::new(),
            },
        )
        .unwrap()
        .build()
        .await
        .unwrap()
}
