#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use common::link::{Fake, SENT_ID, State, device};
use common::{Bus, BusKind, Core, LONG_WAIT, eventually, published, snap};
use mars_core_proto::Role;
use serde_json::{Value, json};

fn link_core(bus: &Bus) -> Core {
    Core::start_with(
        &["--modules", "link"],
        &[("DBUS_SESSION_BUS_ADDRESS", &bus.address)],
    )
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

fn phone_and_tablet(phone_via: &str) -> State {
    State {
        devices: vec![
            device("tab-key", "Tab", ""),
            device("phone-key", "Phone", phone_via),
        ],
        ..State::default()
    }
}

#[test]
fn the_bar_icon_shows_only_while_a_device_is_linked_and_follows_transfers() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, phone_and_tablet("cable")));
    let core = link_core(&bus);
    let bar = || snap(&core.socket(), "link.bar");
    eventually(LONG_WAIT, || bar()["glyph"] == "phone");
    assert_eq!(bar()["tooltip"], "Phone");
    assert_eq!(bar()["progress"], -1.0);
    rt.block_on(fake.report_transfer(&(
        5,
        "phone-key".into(),
        true,
        "sending".into(),
        25,
        100,
        String::new(),
    )));
    eventually(LONG_WAIT, || bar()["progress"] == 0.25);
    rt.block_on(fake.report_transfer(&(
        5,
        "phone-key".into(),
        true,
        "done".into(),
        100,
        100,
        String::new(),
    )));
    eventually(LONG_WAIT, || bar()["finished"] == 1);
    assert_eq!(bar()["progress"], -1.0);
    rt.block_on(fake.set_via("phone-key", ""));
    eventually(LONG_WAIT, || bar() == Value::Null);
}

#[test]
fn the_panels_commands_become_the_services_calls() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, phone_and_tablet("wifi")));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "link.bar")["glyph"] == "phone"
    });
    let mut ui = core.client(Role::Ui);
    let mut call = |verb: &str, args: Value| ui.call(verb, args).unwrap();
    call(
        "link.send",
        json!({"key": "phone-key", "urls": ["file:///tmp/a%20b.txt", "https://example.org/"], "text": "hi"}),
    )
    .unwrap();
    call("link.sound", json!({"key": "phone-key", "on": true})).unwrap();
    call("link.webcam", json!({"key": "phone-key", "on": true})).unwrap();
    call("link.webcam", json!({"key": "phone-key", "on": false})).unwrap();
    call("link.lens", json!({"key": "phone-key", "lens": "back"})).unwrap();
    call("link.microphone", json!({"key": "phone-key", "on": true})).unwrap();
    assert_eq!(
        fake.calls(),
        [
            "SendFiles phone-key /tmp/a b.txt",
            "OpenUrl phone-key https://example.org/",
            "SendText phone-key hi",
            "SetSpeaker phone-key true",
            "SetCameraOffered phone-key true",
            "SetCameraOffered phone-key false",
            "SetCameraLens phone-key back",
            "SetMicrophoneSource phone-key|",
        ]
    );
    let unknown = call("link.sound", json!({"key": "nobody", "on": true}));
    assert_eq!(unknown.unwrap_err().code, "not_found");
    let not_running = call("link.cancel_transfer", json!({"id": SENT_ID}));
    assert_eq!(not_running.unwrap_err().code, "not_found");
    rt.block_on(fake.report_transfer(&(
        SENT_ID,
        "phone-key".into(),
        true,
        "sending".into(),
        1,
        9,
        String::new(),
    )));
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "link.bar")["progress"] != -1.0
    });
    call("link.cancel_transfer", json!({"id": SENT_ID})).unwrap();
    assert_eq!(
        fake.calls().last().unwrap(),
        &format!("CancelTransfer {SENT_ID}")
    );
}

#[test]
fn the_devices_topic_is_built_only_while_the_panel_or_shelf_shows() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, phone_and_tablet("wifi")));
    let core = link_core(&bus);
    let devices = || snap(&core.socket(), "link.devices");
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "link.bar")["glyph"] == "phone"
    });
    assert!(!published(&core.socket(), "link.devices"));
    let mut ui = core.client(Role::Ui);
    ui.call("ui.shown", json!({"surfaces": ["bar", "devices.shelf"]}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || devices()["devices"][0]["key"] == "phone-key");
    assert_eq!(devices()["devices"][0]["reachable"], true);
    assert_eq!(
        (
            &devices()["devices"][1]["key"],
            &devices()["devices"][1]["reachable"]
        ),
        (&json!("tab-key"), &json!(false))
    );
    assert!(devices()["pointer_sharing"].is_null());
    ui.call("link.send", json!({"key": "phone-key", "text": "x"}))
        .unwrap()
        .unwrap();
    rt.block_on(fake.report_transfer(&(
        SENT_ID,
        "phone-key".into(),
        true,
        "done".into(),
        3,
        3,
        String::new(),
    )));
    eventually(LONG_WAIT, || devices()["transfers"][0]["state"] == "done");
    assert_eq!(devices()["transfers"][0]["device"], "Phone");
    assert_eq!(devices()["devices"][0]["link"], "wifi");
    ui.call("link.clear_transfers", json!({})).unwrap().unwrap();
    eventually(LONG_WAIT, || devices()["transfers"] == json!([]));
    ui.call("ui.shown", json!({"surfaces": ["bar"]}))
        .unwrap()
        .unwrap();
    rt.block_on(fake.report_transfer(&(
        7,
        "phone-key".into(),
        true,
        "sending".into(),
        0,
        9,
        String::new(),
    )));
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "link.bar")["progress"] == 0.0
    });
    assert_eq!(devices()["transfers"], json!([]));
}

#[test]
fn a_look_shows_in_the_list_and_the_panel_and_ends_when_the_device_is_reached() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, phone_and_tablet("wifi")));
    let core = link_core(&bus);
    let listed = || snap(&core.socket(), "link")["devices"][1].clone();
    let pictured = || snap(&core.socket(), "link.devices")["devices"][1].clone();
    eventually(LONG_WAIT, || listed()["key"] == "tab-key");
    assert_eq!(listed()["look"], "");
    let mut ui = core.client(Role::Ui);

    ui.call("link.look", json!({"key": "tab-key"}))
        .unwrap()
        .unwrap();
    assert_eq!(listed()["look"], "looking");
    assert_eq!(fake.calls(), ["LookNow"]);
    ui.call("ui.shown", json!({"surfaces": ["bar", "devices"]}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || pictured()["look"] == "looking");
    assert_eq!(pictured()["reachable"], false);

    rt.block_on(fake.set_via("tab-key", "wifi_direct"));
    eventually(LONG_WAIT, || pictured()["reachable"] == true);
    assert_eq!(pictured()["look"], "");
    assert_eq!(listed()["look"], "");
}

#[test]
fn the_panels_webcam_is_off_until_the_service_answers_and_on_for_a_device_with_no_row() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, phone_and_tablet("wifi")));
    let core = link_core(&bus);
    let phone = || snap(&core.socket(), "link.devices")["devices"][0].clone();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "link.bar")["glyph"] == "phone"
    });
    let mut ui = core.client(Role::Ui);
    ui.call("ui.shown", json!({"surfaces": ["bar", "devices"]}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || phone()["key"] == "phone-key");
    assert_eq!(phone()["webcam"], false);
    rt.block_on(fake.set_cameras(Vec::new()));
    eventually(LONG_WAIT, || phone()["webcam"] == true);
    let withheld = (
        "phone-key".to_string(),
        "withheld".to_string(),
        String::new(),
        String::new(),
        Vec::new(),
    );
    rt.block_on(fake.set_cameras(vec![withheld]));
    eventually(LONG_WAIT, || phone()["webcam"] == false);
}

#[test]
fn a_devices_lenses_are_told_while_no_panel_is_shown() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, phone_and_tablet("wifi")));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "link.bar")["glyph"] == "phone"
    });
    let row = |key: &str, state: &str| {
        (
            key.to_string(),
            state.to_string(),
            String::new(),
            "front".to_string(),
            vec!["back".to_string(), "front".to_string()],
        )
    };
    let rows = vec![row("phone-key", "ready"), row("tab-key", "withheld")];
    rt.block_on(fake.set_cameras(rows));
    let told = json!({"phone-key": {"lens": "front", "lenses": ["back", "front"]}});
    eventually(LONG_WAIT, || snap(&core.socket(), "link.lenses") == told);
}
