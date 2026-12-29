#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::HashMap;
use std::fs;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::{Bus, BusKind, Core, SAVED_WITHIN, SHORT_WAIT, eventually, next, snap};
use futures_util::StreamExt;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use serde_json::{Value, json};
use zbus::zvariant;

const NAME: &str = "org.mars.DevNotifications";
const PATH: &str = "/org/freedesktop/Notifications";
const IFACE: &str = "org.freedesktop.Notifications";
const DEFAULT_TIMEOUT: i32 = -1;
const RECEIVE_POLL: Duration = Duration::from_millis(50);

impl Bus {
    fn core(&self, extra: &[&str]) -> Core {
        let mut args = vec!["--modules", "notify,test"];
        args.extend_from_slice(extra);
        let core = Core::start_with(
            &args,
            &[("DBUS_SESSION_BUS_ADDRESS", self.address.as_str())],
        );
        eventually(SHORT_WAIT, || {
            snap(&core.socket(), "notify")["server"] == "owned"
        });
        core
    }
}

struct App {
    proxy_taken: Option<zbus::Proxy<'static>>,
    signals_taken: Option<zbus::MessageStream>,
    rt: tokio::runtime::Runtime,
}

impl Drop for App {
    fn drop(&mut self) {
        let _inside_the_runtime = self.rt.enter();
        drop(self.signals_taken.take());
        drop(self.proxy_taken.take());
    }
}

impl App {
    fn connect(bus: &Bus) -> App {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let (proxy, signals) = rt.block_on(async {
            let conn = zbus::connection::Builder::address(bus.address.as_str())
                .unwrap()
                .build()
                .await
                .unwrap();
            let rule = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface(IFACE)
                .unwrap()
                .build();
            let signals = zbus::MessageStream::for_match_rule(rule, &conn, None)
                .await
                .unwrap();
            let proxy = zbus::Proxy::new(&conn, NAME, PATH, IFACE).await.unwrap();
            (proxy, signals)
        });
        App {
            proxy_taken: Some(proxy),
            signals_taken: Some(signals),
            rt,
        }
    }

    fn proxy(&self) -> &zbus::Proxy<'static> {
        self.proxy_taken.as_ref().unwrap()
    }

    fn notify(
        &self,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, zvariant::Value<'_>>,
    ) -> u32 {
        let (app, replaces, icon) = ("Test App", 0u32, "");
        let reply = self.rt.block_on(async {
            self.proxy()
                .call_method(
                    "Notify",
                    &(
                        app,
                        replaces,
                        icon,
                        summary,
                        body,
                        actions,
                        hints,
                        DEFAULT_TIMEOUT,
                    ),
                )
                .await
                .unwrap()
        });
        reply.body().deserialize::<u32>().unwrap()
    }

    fn notify_for(&self, summary: &str, body: &str, timeout_ms: i32) -> u32 {
        let (app, replaces, icon, actions) = ("Test App", 0u32, "", Vec::<&str>::new());
        let reply = self.rt.block_on(async {
            self.proxy()
                .call_method(
                    "Notify",
                    &(
                        app,
                        replaces,
                        icon,
                        summary,
                        body,
                        actions,
                        no_hints(),
                        timeout_ms,
                    ),
                )
                .await
                .unwrap()
        });
        reply.body().deserialize::<u32>().unwrap()
    }

    fn call<Answer>(&self, method: &str) -> Answer
    where
        Answer: for<'de> serde::Deserialize<'de> + zvariant::Type,
    {
        self.rt.block_on(async {
            self.proxy()
                .call_method(method, &())
                .await
                .unwrap()
                .body()
                .deserialize()
                .unwrap()
        })
    }

    fn close(&self, id: u32) {
        self.rt.block_on(async {
            self.proxy()
                .call_method("CloseNotification", &(id,))
                .await
                .unwrap()
        });
    }

    fn signal(&mut self, wait: Duration) -> Option<(String, Value)> {
        let signals = self.signals_taken.as_mut().unwrap();
        self.rt.block_on(async {
            let msg = tokio::time::timeout(wait, signals.next())
                .await
                .ok()??
                .ok()?;
            let header = msg.header();
            let member = header.member()?.to_string();
            let args = match member.as_str() {
                "NotificationClosed" => json!(msg.body().deserialize::<(u32, u32)>().ok()?),
                _ => json!(msg.body().deserialize::<(u32, String)>().ok()?),
            };
            Some((member, args))
        })
    }
}

fn no_hints() -> HashMap<&'static str, zvariant::Value<'static>> {
    HashMap::new()
}

fn following(core: &Core, topics: &[&str]) -> (Client, Mirror) {
    let mut c = core.client(Role::Ctl);
    c.sub(topics).unwrap().unwrap();
    let mut m = Mirror::new();
    while !topics.iter().all(|t| m.ready(t)) {
        m.apply(&next(&mut c, Duration::from_secs(3))).unwrap();
    }
    (c, m)
}

fn ids(m: &Mirror, topic: &str) -> Vec<String> {
    m.get(topic)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect()
}

fn wait(c: &mut Client, m: &mut Mirror, secs: u64, f: impl Fn(&Mirror) -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !f(m) {
        assert!(Instant::now() < end, "not true in {secs} s: {:?}", m.topics);
        if let Some(msg) = c.recv_timeout(RECEIVE_POLL).unwrap() {
            m.apply(&msg).unwrap();
        }
    }
}

#[test]
fn the_server_says_who_it_is_and_what_it_can_do() {
    let bus = Bus::start(BusKind::Session);
    let _core = bus.core(&[]);
    let app = App::connect(&bus);
    let info: (String, String, String, String) = app.call("GetServerInformation");
    assert_eq!(
        info,
        (
            "mars-shell".into(),
            "marsian".into(),
            "1".into(),
            "1.2".into()
        )
    );
    let capabilities: Vec<String> = app.call("GetCapabilities");
    assert_eq!(
        capabilities,
        [
            "actions",
            "inline-reply",
            "body",
            "body-markup",
            "body-hyperlinks",
            "icon-static",
            "persistence"
        ]
    );
}

#[test]
fn a_notification_arrives_toasts_and_its_toast_leaves_on_time() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&[]);
    let mut app = App::connect(&bus);
    let (mut c, mut m) = following(&core, &["notify.list", "notify.toasts", "notify"]);
    assert_eq!(m.get("notify").unwrap()["server"], "owned");
    let t0 = Instant::now();
    let id = app.notify_for(
        "Hello  there",
        "Your <b>login</b> code is 123456<br>bye",
        400,
    );
    assert_eq!(id, 1);
    wait(&mut c, &mut m, 2, |m| ids(m, "notify.toasts") == ["1"]);
    let row = m.get("notify.list").unwrap()[0].clone();
    assert_eq!(row["summary"], "Hello there");
    assert_eq!(row["body"], "Your <b>login</b> code is 123456\nbye");
    assert_eq!(row["code"], "123456");
    assert!(row["ts"].as_i64().is_some_and(|ts| ts > 0));
    assert_eq!(
        (row["app"].as_str(), row["group"].as_str()),
        (Some("Test App"), Some("Test App"))
    );
    wait(&mut c, &mut m, 2, |m| ids(m, "notify.toasts").is_empty());
    let took = t0.elapsed();
    assert!(
        took >= Duration::from_millis(390) && took < Duration::from_millis(900),
        "the toast left after {took:?}"
    );
    assert_eq!(ids(&m, "notify.list"), ["1"], "it stays in the center");
    assert!(
        app.signal(Duration::from_millis(200)).is_none(),
        "and its app hears nothing"
    );
}

#[test]
fn a_code_is_offered_whatever_becomes_of_its_note_and_the_newest_of_a_chat() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&[]);
    let app = App::connect(&bus);
    let (mut c, mut m) = following(&core, &["notify.code"]);
    assert_eq!(m.get("notify.code").unwrap()["code"], json!(null));
    let id = app.notify(
        "Messages on a phone\u{2063}Example",
        "Your OTP is 123456. Do not share it.",
        &[],
        no_hints(),
    );
    wait(&mut c, &mut m, 2, |m| {
        m.get("notify.code").unwrap()["code"] == "123456"
    });
    let told = m.get("notify.code").unwrap();
    assert_eq!(
        (told["app"].as_str(), told["from"].as_str()),
        (Some("Messages on a phone"), Some("Example"))
    );
    app.close(id);
    app.notify(
        "Example",
        "Your code is 123456\nYour code is 654321",
        &["copy:654321", "Copy 654321"],
        no_hints(),
    );
    wait(&mut c, &mut m, 2, |m| {
        m.get("notify.code").unwrap()["code"] == "654321"
    });
}

#[test]
fn closing_by_the_app_removes_it_with_reason_3_and_an_unknown_id_says_nothing() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&[]);
    let mut app = App::connect(&bus);
    let (mut c, mut m) = following(&core, &["notify.list"]);
    let id = app.notify("Hello", "", &[], no_hints());
    wait(&mut c, &mut m, 2, |m| {
        ids(m, "notify.list") == [id.to_string()]
    });
    app.close(id);
    assert_eq!(
        app.signal(Duration::from_secs(2)),
        Some(("NotificationClosed".into(), json!([id, 3])))
    );
    wait(&mut c, &mut m, 2, |m| ids(m, "notify.list").is_empty());
    let unknown_id = 77;
    app.close(unknown_id);
    assert!(app.signal(Duration::from_millis(200)).is_none());
}

#[test]
fn a_click_sends_the_token_then_the_action_then_closes() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&[]);
    let mut app = App::connect(&bus);
    let id = app.notify(
        "Message",
        "hi",
        &["default", "Open", "reply", "Reply"],
        no_hints(),
    );
    let mut ui = core.client(Role::Ui);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "notify.list")
            .as_array()
            .is_some_and(|a| a.len() == 1)
    });
    let row = snap(&core.socket(), "notify.list")[0].clone();
    assert_eq!(
        (row["default"].as_bool(), row["actions"].clone()),
        (Some(true), json!([["reply", "Reply"]]))
    );
    ui.call(
        "notify.invoke",
        json!({"id": id, "key": "default", "token": "xdg-token"}),
    )
    .unwrap()
    .unwrap();
    let got: Vec<(String, Value)> = (0..3)
        .map(|_| app.signal(Duration::from_secs(2)).unwrap())
        .collect();
    assert_eq!(
        got,
        [
            ("ActivationToken".into(), json!([id, "xdg-token"])),
            ("ActionInvoked".into(), json!([id, "default"])),
            ("NotificationClosed".into(), json!([id, 2])),
        ]
    );
    assert_eq!(
        ui.call("notify.invoke", json!({"id": 99}))
            .unwrap()
            .unwrap_err()
            .code,
        "not_found"
    );
}

fn raw_pixels(width: i32, height: i32, gray: u8) -> zvariant::Value<'static> {
    let rgb_channels = 3;
    let pixels = vec![gray; usize::try_from(width * height * rgb_channels).unwrap()];
    let image = zvariant::Structure::from((
        width,
        height,
        width * rgb_channels,
        false,
        8i32,
        rgb_channels,
        pixels,
    ));
    zvariant::Value::from(image)
}

#[test]
fn raw_pixels_become_a_png_that_goes_with_its_note() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&[]);
    let app = App::connect(&bus);
    let mut hints = HashMap::new();
    hints.insert("image-data", raw_pixels(300, 200, 120));
    let id = app.notify("Screenshot", "", &[], hints);
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "notify.list")
            .as_array()
            .is_some_and(|a| a.len() == 1)
    });
    let row = snap(&core.socket(), "notify.list")[0].clone();
    let picture = PathBuf::from(
        row["picture"]
            .as_str()
            .unwrap_or_else(|| panic!("{row}\n{}", core.log()))
            .to_string(),
    );
    assert!(picture.starts_with(core.dir.join("notify")), "{picture:?}");
    let bytes = fs::read(&picture).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        u32::from_be_bytes(bytes[16..20].try_into().unwrap()),
        106,
        "300x200 fits into 160 as 160x106; its middle square is 106"
    );
    let mut c = core.client(Role::Ctl);
    c.call("notify.dismiss", json!({"id": id}))
        .unwrap()
        .unwrap();
    eventually(SHORT_WAIT, || !picture.exists());
}

#[test]
fn do_not_disturb_from_the_front_door_is_kept_in_its_file() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&["--modules", "notify,test,osd"]);
    let app = App::connect(&bus);
    let (mut c, mut m) = following(&core, &["notify", "notify.toasts"]);
    let door = UnixDatagram::unbound().unwrap();
    door.send_to(b"send\0notifications\0dnd\0on", core.front())
        .unwrap();
    wait(&mut c, &mut m, 2, |m| {
        m.get("notify").unwrap()["dnd"] == true
    });
    let file = core.dir.join("state/mars/notifications.json");
    eventually(SAVED_WITHIN, || {
        fs::read_to_string(&file).is_ok_and(|t| t.contains("true"))
    });
    app.notify("quiet please", "", &[], no_hints());
    let mut urgent = HashMap::new();
    urgent.insert("urgency", zvariant::Value::U8(2));
    app.notify("says it is urgent", "", &[], urgent.clone());
    urgent.insert("x-mars-own", zvariant::Value::Bool(true));
    let ours = app.notify("the screen didn't lock", "", &[], urgent);
    wait(&mut c, &mut m, 2, |m| {
        ids(m, "notify.toasts") == [ours.to_string()]
    });
    door.send_to(b"send\0notifications\0dnd\0whatever", core.front())
        .unwrap();
    wait(&mut c, &mut m, 2, |m| {
        m.get("notify").unwrap()["dnd"] == false
    });
}

#[test]
fn whatever_key_is_turned_off_mars_itself_still_speaks_and_is_never_listed() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&[]);
    let app = App::connect(&bus);
    let (mut settings, mut m) = following(&core, &["notify.toasts", "notify.list", "notify.apps"]);
    let off = |key: &str| json!({"key": key, "level": "off"});
    for key in [
        "Test App",
        "name:test app",
        "other",
        "mars",
        "name:mars",
        "x-mars-own",
    ] {
        settings.call("notify.app", off(key)).unwrap().unwrap();
    }
    assert!(settings.call("notify.app", off("")).unwrap().is_err());
    app.notify("from the app that is off", "", &[], no_hints());
    let mut hints = HashMap::new();
    hints.insert("x-mars-own", zvariant::Value::Bool(true));
    let ours = app.notify("the screen didn't lock", "", &[], hints);
    wait(&mut settings, &mut m, 2, |m| {
        ids(m, "notify.toasts") == [ours.to_string()]
    });
    assert_eq!(ids(&m, "notify.list"), [ours.to_string()]);
    let listed = m.get("notify.list").unwrap()[0]["key"].clone();
    assert!(
        listed.is_null() || listed == "",
        "no key to act on: {listed}"
    );
    wait(&mut settings, &mut m, 2, |m| {
        let apps = m.get("notify.apps").unwrap().as_array().unwrap();
        let sent = |app: &&Value| app["count"] != 0;
        let senders: Vec<&Value> = apps.iter().filter(sent).collect();
        senders.len() == 1 && senders[0]["id"] == "name:test app"
    });
}

#[test]
fn do_not_disturb_for_a_while_ends_by_itself_and_its_end_is_kept() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&["--modules", "notify,test,osd"]);
    let (mut c, mut m) = following(&core, &["notify"]);
    let mut ctl = core.client(Role::Ctl);
    ctl.call("notify.dnd", json!({"on": true, "for_s": 3600}))
        .unwrap()
        .unwrap();
    wait(&mut c, &mut m, 2, |m| {
        m.get("notify").unwrap()["dnd_until"].is_u64()
    });
    let file = core.dir.join("state/mars/notifications.json");
    let saved = || -> Value {
        let text = fs::read_to_string(&file).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    };
    eventually(SAVED_WITHIN, || saved()["until"].is_u64());
    ctl.call("notify.dnd", json!({"on": true, "for_s": 1}))
        .unwrap()
        .unwrap();
    wait(&mut c, &mut m, 2, |m| {
        m.get("notify").unwrap()["dnd"] == true
    });
    wait(&mut c, &mut m, 2, |m| {
        let state = m.get("notify").unwrap();
        state["dnd"] == false && state["dnd_until"].is_null()
    });
    eventually(SAVED_WITHIN, || {
        let saved = saved();
        saved["dnd"] == false && saved["until"].is_null()
    });
    ctl.call("notify.dnd", json!({"on": true, "for_s": 3600}))
        .unwrap()
        .unwrap();
    ctl.call("notify.dnd", json!({"on": true}))
        .unwrap()
        .unwrap();
    wait(&mut c, &mut m, 2, |m| {
        let state = m.get("notify").unwrap();
        state["dnd"] == true && state["dnd_until"].is_null()
    });
}

#[test]
fn a_hook_takes_or_holds_back_a_notification() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&[]);
    let mut app = App::connect(&bus);
    let (mut c, mut m) = following(&core, &["notify.list"]);
    let quiet = app.notify("[quiet] Claude needs your permission", "", &[], no_hints());
    assert_eq!(
        app.signal(Duration::from_secs(2)),
        Some(("NotificationClosed".into(), json!([quiet, 1]))),
        "id first, then closed: expired"
    );
    let t0 = Instant::now();
    let maybe = app.notify("[maybe] not sure yet", "", &[], no_hints());
    wait(&mut c, &mut m, 2, |m| {
        ids(m, "notify.list") == [maybe.to_string()]
    });
    assert!(
        t0.elapsed() >= Duration::from_millis(290),
        "held back 300 ms: {:?}",
        t0.elapsed()
    );
}

#[test]
fn a_sync_key_makes_one_notification_of_many_and_a_post_with_it_replaces_them() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&[]);
    let app = App::connect(&bus);
    let hint = || {
        let mut h = HashMap::new();
        h.insert(
            "x-canonical-private-synchronous",
            zvariant::Value::from("vpn"),
        );
        h
    };
    let a = app.notify("VPN reconnecting", "", &[], hint());
    let b = app.notify("VPN back", "", &[], hint());
    assert_eq!(a, b);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "notify.list")
            .as_array()
            .is_some_and(|r| r.len() == 1 && r[0]["summary"] == "VPN back")
    });
    let mut c = core.client(Role::Ctl);
    let posted = c
        .call(
            "notify.post",
            json!({"app": "VPN", "summary": "VPN off", "key": "vpn"}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(posted["id"], a);
}

#[test]
fn an_open_center_keeps_toasts_away() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&[]);
    let app = App::connect(&bus);
    let (mut c, mut m) = following(&core, &["notify.toasts", "notify.list"]);
    app.notify("one", "", &[], no_hints());
    wait(&mut c, &mut m, 2, |m| ids(m, "notify.toasts").len() == 1);
    let mut ui = core.client(Role::Ui);
    ui.call("ui.shown", json!({"surfaces": ["bar", "notifications"]}))
        .unwrap()
        .unwrap();
    wait(&mut c, &mut m, 2, |m| ids(m, "notify.toasts").is_empty());
    app.notify("two", "", &[], no_hints());
    wait(&mut c, &mut m, 2, |m| ids(m, "notify.list").len() == 2);
    assert!(ids(&m, "notify.toasts").is_empty());
}

#[test]
fn the_dev_server_never_takes_the_real_name() {
    let bus = Bus::start(BusKind::Session);
    let _core = bus.core(&[]);
    let app = App::connect(&bus);
    let owners: (bool, bool) = app.rt.block_on(async {
        let dbus = zbus::fdo::DBusProxy::new(app.proxy().connection())
            .await
            .unwrap();
        let real = dbus
            .name_has_owner(IFACE.try_into().unwrap())
            .await
            .unwrap();
        let dev = dbus.name_has_owner(NAME.try_into().unwrap()).await.unwrap();
        (real, dev)
    });
    assert_eq!(owners, (false, true));
}

#[test]
fn allowed_to_act_it_takes_the_desktops_name_from_the_server_before() {
    let bus = Bus::start(BusKind::Session);
    let app = App::connect(&bus);
    let before = app.rt.block_on(async {
        let conn = zbus::connection::Builder::address(bus.address.as_str())
            .unwrap()
            .build()
            .await
            .unwrap();
        let flags = zbus::fdo::RequestNameFlags::AllowReplacement
            | zbus::fdo::RequestNameFlags::ReplaceExisting;
        conn.request_name_with_flags(IFACE, flags).await.unwrap();
        conn
    });
    let core = bus.core(&["--allow", "notify"]);
    let owner_is_core = || {
        app.rt.block_on(async {
            let dbus = zbus::fdo::DBusProxy::new(app.proxy().connection())
                .await
                .unwrap();
            let owner = dbus
                .get_name_owner(IFACE.try_into().unwrap())
                .await
                .unwrap();
            let dev = dbus.name_has_owner(NAME.try_into().unwrap()).await.unwrap();
            Some(owner.as_str()) != before.unique_name().map(|n| n.as_str()) && !dev
        })
    };
    eventually(SHORT_WAIT, owner_is_core);
    let id: u32 = app.rt.block_on(async {
        let real = zbus::Proxy::new(app.proxy().connection(), IFACE, PATH, IFACE)
            .await
            .unwrap();
        let hints: HashMap<&str, zvariant::Value<'_>> = HashMap::new();
        real.call(
            "Notify",
            &(
                "Real",
                0u32,
                "",
                "to the desktop's server",
                "",
                Vec::<&str>::new(),
                hints,
                -1i32,
            ),
        )
        .await
        .unwrap()
    });
    let id = id.to_string();
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "notify.list")[0]["id"] == id.as_str()
    });
}

#[test]
fn an_app_listening_through_the_desktops_name_hears_its_button_after_core_takes_the_name() {
    let bus = Bus::start(BusKind::Session);
    let app = App::connect(&bus);
    let _inside_the_runtime = app.rt.enter();
    let (_server_before, mut pressed) = app.rt.block_on(async {
        let server_before = zbus::connection::Builder::address(bus.address.as_str())
            .unwrap()
            .build()
            .await
            .unwrap();
        let flags = zbus::fdo::RequestNameFlags::AllowReplacement
            | zbus::fdo::RequestNameFlags::ReplaceExisting;
        server_before
            .request_name_with_flags(IFACE, flags)
            .await
            .unwrap();
        let desktop = zbus::Proxy::new(app.proxy().connection(), IFACE, PATH, IFACE)
            .await
            .unwrap();
        let pressed = desktop.receive_signal("ActionInvoked").await.unwrap();
        (server_before, pressed)
    });
    let core = bus.core(&["--allow", "notify"]);
    let id: u32 = app.rt.block_on(async {
        let desktop = zbus::Proxy::new(app.proxy().connection(), IFACE, PATH, IFACE)
            .await
            .unwrap();
        let actions = vec![
            "default",
            "Open",
            "reply",
            "Reply",
            "mark-read",
            "Mark as read",
        ];
        let hints: HashMap<&str, zvariant::Value<'_>> = HashMap::new();
        desktop
            .call(
                "Notify",
                &("Chat", 0u32, "", "Someone", "a line", actions, hints, -1i32),
            )
            .await
            .unwrap()
    });
    let mut ui = core.client(Role::Ui);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "notify.list")[0]["id"] == id.to_string().as_str()
    });
    ui.call(
        "notify.invoke",
        json!({"id": id.to_string(), "key": "mark-read"}),
    )
    .unwrap()
    .unwrap();
    let heard: Option<(u32, String)> = app.rt.block_on(async {
        let signal = tokio::time::timeout(SHORT_WAIT, pressed.next())
            .await
            .ok()??;
        signal.body().deserialize().ok()
    });
    assert_eq!(heard, Some((id, "mark-read".into())));
}

#[test]
fn an_old_note_told_over_the_bus_is_filed_by_its_time_without_a_toast() {
    let bus = Bus::start(BusKind::Session);
    let core = bus.core(&[]);
    let app = App::connect(&bus);
    let (mut c, mut m) = following(&core, &["notify.list", "notify.toasts"]);
    let new = app.notify("New", "", &[], no_hints());
    let posted_ms = 1_700_000_000_123_u64;
    let hints = HashMap::from([
        ("x-mars-no-toast", zvariant::Value::Bool(true)),
        ("x-mars-posted-ms", zvariant::Value::U64(posted_ms)),
    ]);
    let old = app.notify("Old", "", &[], hints);
    wait(&mut c, &mut m, 2, |m| ids(m, "notify.list").len() == 2);
    assert_eq!(ids(&m, "notify.list"), [new.to_string(), old.to_string()]);
    assert_eq!(m.get("notify.list").unwrap()[1]["ts"], json!(posted_ms));
    let last = app.notify("Last", "", &[], no_hints());
    wait(&mut c, &mut m, 2, |m| {
        ids(m, "notify.toasts").contains(&last.to_string())
    });
    assert_eq!(
        ids(&m, "notify.toasts"),
        [last.to_string(), new.to_string()]
    );
}
