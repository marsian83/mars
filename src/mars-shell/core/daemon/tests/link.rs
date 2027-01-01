#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::sync::Arc;

use common::link::{CLOSES_AT, Fake, LINKED_AT, NO_APP, ScreenRow, SetupReport, State, device};
use common::{Bus, BusKind, Core, LONG_WAIT, eventually, snap};
use mars_core_proto::Role;
use serde_json::{Value, json};
use tokio::sync::Notify;

fn link_core(bus: &Bus) -> Core {
    Core::start_with(
        &["--modules", "link"],
        &[("DBUS_SESSION_BUS_ADDRESS", &bus.address)],
    )
}

fn link(core: &Core) -> Value {
    snap(&core.socket(), "link")
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap()
}

fn three_devices() -> State {
    State {
        devices: vec![
            device("tablet-key", "Tablet", ""),
            device("phone-key", "phone", "cable"),
            device("watch-key", "Watch", "wifi"),
        ],
        ..State::default()
    }
}

#[test]
fn without_the_service_it_says_so_and_pairing_is_unavailable() {
    let bus = Bus::start(BusKind::Session);
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["present"] == false);
    assert_eq!(link(&core)["devices"], json!([]));
    let mut ui = core.client(Role::Ui);
    let refused = ui.call("link.pair", json!({})).unwrap().unwrap_err();
    assert_eq!(refused.code, "unavailable");
    let refused = ui
        .call("link.look", json!({"key": "tablet-key"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "unavailable");
}

#[test]
fn paired_devices_are_listed_and_follow_the_service() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, three_devices()));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || {
        link(&core)["devices"]
            .as_array()
            .is_some_and(|d| d.len() == 3)
    });
    let state = link(&core);
    assert_eq!(state["present"], true);
    assert_eq!(state["pairing"], Value::Null);
    let shown: Vec<(&str, &str)> = state["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| (d["name"].as_str().unwrap(), d["link"].as_str().unwrap()))
        .collect();
    assert_eq!(
        shown,
        [("Watch", "wifi"), ("phone", "cable"), ("Tablet", "")]
    );

    rt.block_on(fake.set_via("tablet-key", "wifi_direct"));
    eventually(LONG_WAIT, || {
        link(&core)["devices"][2]["link"] == "wifi_direct"
    });

    drop(rt.block_on(async { fake.conn.close().await }));
    eventually(LONG_WAIT, || link(&core)["present"] == false);
    assert_eq!(link(&core)["devices"], json!([]));
}

#[test]
fn pairing_shows_the_code_asks_and_ends_and_a_paired_end_stays_until_called_off() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, State::default()));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["present"] == true);
    let mut ui = core.client(Role::Ui);

    ui.call("link.pair", json!({})).unwrap().unwrap();
    let rows = link(&core)["pairing"]["rows"].as_array().unwrap().clone();
    assert!(rows.len() >= 21, "a QR code has at least 21 rows");
    assert!(
        rows.iter()
            .all(|row| row.as_str().unwrap().chars().count() == rows.len())
    );
    assert_eq!(link(&core)["pairing"]["asking"], Value::Null);
    assert_eq!(link(&core)["pairing"]["closes_at"], CLOSES_AT);
    assert_eq!(link(&core)["pairing"]["ended"], "");

    rt.block_on(fake.ask_to_pair("Tablet", "tablet-key", "SM-X820", &tablet_screen()));
    eventually(LONG_WAIT, || {
        link(&core)["pairing"]["asking"]["name"] == "Tablet"
    });
    let asking = link(&core)["pairing"]["asking"].clone();
    assert_eq!(asking["answered"], false);
    assert_eq!(asking["model"], "SM-X820");
    let screen = &asking["screen"];
    assert_eq!(
        (&screen["width"], &screen["height"]),
        (&json!(1400), &json!(880))
    );
    assert_eq!(screen["shape"]["corners"], json!([0.05, 0.05, 0.05, 0.05]));
    assert_eq!(screen["shape"]["width_mm"], 266.0);

    ui.call("link.answer", json!({"accept": true}))
        .unwrap()
        .unwrap();
    assert_eq!(link(&core)["pairing"]["ended"], "paired");
    eventually(LONG_WAIT, || {
        fake.calls() == ["StartPairing", "AnswerPairing true", "CancelPairing"]
    });
    assert_eq!(link(&core)["pairing"]["ended"], "paired");
    let refused = ui
        .call("link.answer", json!({"accept": true}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "not_found");

    ui.call("link.cancel", json!({})).unwrap().unwrap();
    assert!(link(&core)["pairing"].is_null());
    assert_eq!(
        fake.calls(),
        ["StartPairing", "AnswerPairing true", "CancelPairing"],
        "the window closed after pairing is not called off again"
    );
}

#[test]
fn a_new_code_right_after_pairing_is_not_closed_by_the_earlier_close() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, State::default()));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["present"] == true);
    let mut ui = core.client(Role::Ui);

    ui.call("link.pair", json!({})).unwrap().unwrap();
    rt.block_on(fake.ask_to_pair("Tablet", "tablet-key", "", &ScreenRow::default()));
    eventually(LONG_WAIT, || !link(&core)["pairing"]["asking"].is_null());
    ui.call("link.answer", json!({"accept": true}))
        .unwrap()
        .unwrap();
    ui.call("link.pair", json!({})).unwrap().unwrap();
    assert_eq!(
        fake.calls(),
        [
            "StartPairing",
            "AnswerPairing true",
            "CancelPairing",
            "StartPairing"
        ]
    );
    assert_eq!(link(&core)["pairing"]["ended"], "");
    assert_eq!(link(&core)["pairing"]["closes_at"], CLOSES_AT);
}

fn tablet_screen() -> ScreenRow {
    (
        1400,
        880,
        0,
        266.0,
        166.4,
        vec![44, 44, 44, 44],
        vec![],
        vec![],
    )
}

#[test]
fn a_code_that_runs_out_or_a_device_that_leaves_says_why_and_an_old_service_still_asks() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, State::default()));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["present"] == true);
    let mut ui = core.client(Role::Ui);

    ui.call("link.pair", json!({})).unwrap().unwrap();
    rt.block_on(fake.end_pairing());
    eventually(LONG_WAIT, || link(&core)["pairing"]["ended"] == "expired");
    assert!(!qr_rows(&link(&core)["pairing"]["rows"]).is_empty());

    ui.call("link.pair", json!({})).unwrap().unwrap();
    assert_eq!(link(&core)["pairing"]["ended"], "");
    rt.block_on(fake.ask_to_pair_as_before("Old phone", "phone-key"));
    eventually(LONG_WAIT, || {
        link(&core)["pairing"]["asking"]["name"] == "Old phone"
    });
    let asking = link(&core)["pairing"]["asking"].clone();
    assert_eq!(
        (&asking["model"], &asking["screen"]),
        (&json!(""), &Value::Null)
    );

    rt.block_on(fake.end_pairing());
    eventually(LONG_WAIT, || link(&core)["pairing"]["ended"] == "failed");
    assert_eq!(link(&core)["pairing"]["asking"]["name"], "Old phone");
    assert_eq!(fake.calls(), ["StartPairing", "StartPairing"]);
}

#[test]
fn calling_pairing_off_closes_it_in_the_service() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, State::default()));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["present"] == true);
    let mut ui = core.client(Role::Ui);

    ui.call("link.cancel", json!({})).unwrap().unwrap();
    assert!(fake.calls().is_empty(), "nothing open, nothing to call off");

    ui.call("link.pair", json!({})).unwrap().unwrap();
    rt.block_on(fake.ask_to_pair("Tablet", "tablet-key", "", &ScreenRow::default()));
    eventually(LONG_WAIT, || !link(&core)["pairing"]["asking"].is_null());
    ui.call("link.answer", json!({"accept": false}))
        .unwrap()
        .unwrap();
    assert_eq!(link(&core)["pairing"]["ended"], "declined");

    ui.call("link.pair", json!({})).unwrap().unwrap();
    ui.call("link.cancel", json!({})).unwrap().unwrap();
    assert!(link(&core)["pairing"].is_null());
    assert_eq!(
        fake.calls(),
        [
            "StartPairing",
            "AnswerPairing false",
            "StartPairing",
            "CancelPairing"
        ]
    );
}

#[test]
fn a_device_can_be_pinged_and_forgotten() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, three_devices()));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || {
        link(&core)["devices"]
            .as_array()
            .is_some_and(|d| d.len() == 3)
    });
    let mut ui = core.client(Role::Ui);

    ui.call("link.ping", json!({"key": "phone-key"}))
        .unwrap()
        .unwrap();
    let refused = ui
        .call("link.ping", json!({"key": "tablet-key"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (refused.code.as_str(), refused.msg.as_str()),
        ("failed", "Tablet isn't connected")
    );
    let refused = ui
        .call("link.forget", json!({"key": "nobody"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "not_found");

    ui.call("link.forget", json!({"key": "tablet-key"}))
        .unwrap()
        .unwrap();
    let names: Vec<Value> = link(&core)["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].clone())
        .collect();
    assert_eq!(names, [json!("Watch"), json!("phone")]);
    assert_eq!(
        fake.calls(),
        ["Ping phone-key", "Ping tablet-key", "Forget tablet-key"]
    );
}

#[test]
fn links_from_a_device_can_be_set_to_wait_for_open() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, three_devices()));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || {
        link(&core)["devices"]
            .as_array()
            .is_some_and(|d| d.len() == 3)
    });
    let opens = |core: &Core| -> Vec<Value> {
        link(core)["devices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["opens_links"].clone())
            .collect()
    };
    assert_eq!(opens(&core), [json!(true), json!(true), json!(true)]);
    let mut ui = core.client(Role::Ui);

    ui.call("link.open_links", json!({"key": "phone-key", "on": false}))
        .unwrap()
        .unwrap();
    assert_eq!(opens(&core), [json!(true), json!(false), json!(true)]);
    let refused = ui
        .call("link.open_links", json!({"key": "phone-key"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
    assert_eq!(fake.calls(), ["SetOpensLinks phone-key false"]);
}

#[test]
fn a_device_can_be_renamed_and_its_notifications_hidden() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, three_devices()));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["devices"][1]["name"] == "phone");
    assert_eq!(link(&core)["devices"][1]["seen"], LINKED_AT);
    let mut ui = core.client(Role::Ui);
    let mut call = |verb: &str, args: Value| ui.call(verb, args).unwrap();

    call(
        "link.rename",
        json!({"key": "phone-key", "name": " Work phone "}),
    )
    .unwrap();
    call(
        "link.notifications",
        json!({"key": "phone-key", "on": false}),
    )
    .unwrap();
    let phone = link(&core)["devices"][1].clone();
    assert_eq!(phone["name"], "Work phone");
    assert_eq!(phone["notifications"], false);
    let nameless = call("link.rename", json!({"key": "phone-key"}));
    assert_eq!(nameless.unwrap_err().code, "bad_request");
    let unknown = call("link.rename", json!({"key": "nobody", "name": "A"}));
    assert_eq!(unknown.unwrap_err().code, "not_found");
    assert_eq!(
        fake.calls(),
        [
            "Rename phone-key Work phone",
            "SetShowsNotifications phone-key false"
        ]
    );
}

#[test]
fn preferences_for_every_device_are_shown_changed_and_followed() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let received = "/home/alice/Downloads/mars-link";
    let state = State {
        preferences: (true, true, String::new(), received.into()),
        ..three_devices()
    };
    let fake = rt.block_on(Fake::start(&bus.address, state));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || {
        link(&core)["preferences"]
            == json!({"share_copies": true, "direct_wifi": true, "chosen_folder": "",
                      "usual_folder": received})
    });
    let mut ui = core.client(Role::Ui);
    for (verb, args) in [
        ("link.share_copies", json!({"on": false})),
        ("link.direct_wifi", json!({"on": false})),
        ("link.default_folder", json!({})),
    ] {
        ui.call(verb, args).unwrap().unwrap();
    }
    let shown = link(&core)["preferences"].clone();
    assert_eq!(
        (&shown["share_copies"], &shown["direct_wifi"]),
        (&json!(false), &json!(false))
    );
    assert_eq!(
        fake.calls(),
        [
            "SetSharesCopies false",
            "SetDirectWifi false",
            "SetReceivedFolder |"
        ]
    );
    rt.block_on(fake.change_preferences((true, false, "/srv/phone".into(), received.into())));
    eventually(LONG_WAIT, || {
        link(&core)["preferences"]["chosen_folder"] == "/srv/phone"
    });
}

#[test]
fn a_look_without_a_key_looks_for_every_device_that_is_away_at_once() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let state = State {
        devices: vec![
            device("tablet-key", "Tablet", ""),
            device("phone-key", "phone", "wifi"),
            device("spare-key", "Spare", ""),
        ],
        ..State::default()
    };
    let fake = rt.block_on(Fake::start(&bus.address, state));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["devices"][2]["name"] == "Tablet");
    let mut ui = core.client(Role::Ui);
    ui.call("link.look", json!({})).unwrap().unwrap();
    let looks: Vec<Value> = link(&core)["devices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|device| device["look"].clone())
        .collect();
    assert_eq!(looks, [json!(""), json!("looking"), json!("looking")]);
    assert_eq!(fake.calls(), ["LookNow"]);
}

#[test]
fn a_device_that_can_ring_is_rung_and_stopped() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let state = State {
        rings: vec![("phone-key".into(), false)],
        ..three_devices()
    };
    let fake = rt.block_on(Fake::start(&bus.address, state));
    let core = link_core(&bus);
    let ring = |key: &str| {
        let devices = link(&core)["devices"].as_array().cloned()?;
        let device = devices.into_iter().find(|device| device["key"] == key)?;
        Some(device["ring"].clone())
    };
    eventually(LONG_WAIT, || ring("phone-key") == Some(json!("ready")));
    assert_eq!(ring("tablet-key"), Some(json!("")));
    let mut ui = core.client(Role::Ui);
    ui.call("link.ring", json!({"key": "phone-key", "on": true}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || ring("phone-key") == Some(json!("ringing")));
    assert_eq!(fake.calls(), ["Ring phone-key true"]);
    let refused = ui
        .call("link.ring", json!({"key": "tablet-key", "on": true}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "failed");
}

#[test]
fn an_observing_core_changes_nothing() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, three_devices()));
    let core = Core::start_with(
        &["--modules", "link", "--observe"],
        &[("DBUS_SESSION_BUS_ADDRESS", &bus.address)],
    );
    eventually(LONG_WAIT, || {
        link(&core)["devices"]
            .as_array()
            .is_some_and(|d| d.len() == 3)
    });
    let mut ui = core.client(Role::Ui);
    for (verb, args) in [
        ("link.pair", json!({})),
        ("link.setup", json!({})),
        ("link.forget", json!({"key": "phone-key"})),
        ("link.open_links", json!({"key": "phone-key", "on": false})),
        (
            "link.notifications",
            json!({"key": "phone-key", "on": false}),
        ),
        ("link.rename", json!({"key": "phone-key", "name": "Work"})),
        ("link.share_copies", json!({"on": false})),
        ("link.default_folder", json!({})),
        ("link.ping", json!({"key": "phone-key"})),
        ("link.look", json!({"key": "tablet-key"})),
        (
            "link.together",
            json!({"sinks": ["a", "b"], "description": "A + B"}),
        ),
    ] {
        assert_eq!(ui.call(verb, args).unwrap().unwrap_err().code, "denied");
    }
    assert!(fake.calls().is_empty());
}

#[test]
fn a_look_mars_link_refuses_fails_with_its_words_and_stops_looking() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(
        &bus.address,
        State {
            refuse_look: Some("Wi-Fi is off".into()),
            ..three_devices()
        },
    ));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || {
        link(&core)["devices"][2]["key"] == "tablet-key"
    });
    let mut ui = core.client(Role::Ui);

    let refused = ui
        .call("link.look", json!({"key": "tablet-key"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (refused.code.as_str(), refused.msg.contains("Wi-Fi is off")),
        ("failed", true)
    );
    assert_eq!(link(&core)["devices"][2]["look"], "");
    let unknown = ui
        .call("link.look", json!({"key": "nobody"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(unknown.code, "not_found");
    assert_eq!(fake.calls(), ["LookNow"]);
}

fn sound_row(state: &str, microphone_state: &str) -> common::link::SoundRow {
    (
        "tab-key".into(),
        "Tab".into(),
        "mars-link.speaker.TABKEY00".into(),
        state.into(),
        "mars-link.microphone.TABKEY00".into(),
        microphone_state.into(),
    )
}

fn sound(core: &Core) -> Value {
    snap(&core.socket(), "link.sound")
}

#[test]
fn sound_outputs_show_what_each_device_needs_and_follow_the_service() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(
        &bus.address,
        State {
            sound: vec![sound_row("allow", "off")],
            ..State::default()
        },
    ));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || {
        sound(&core)["nodes"]["mars-link.speaker.TABKEY00"]["note"] == "Tap Allow on Tab"
    });
    assert_eq!(sound(&core)["present"], true);
    assert_eq!(sound(&core)["together"], Value::Null);
    assert_eq!(
        sound(&core)["nodes"]["mars-link.microphone.TABKEY00"]["note"],
        ""
    );

    rt.block_on(fake.set_sound(vec![sound_row("playing", "denied")]));
    eventually(LONG_WAIT, || {
        sound(&core)["nodes"]["mars-link.microphone.TABKEY00"]["trouble"] == true
    });
    assert_eq!(
        sound(&core)["nodes"]["mars-link.speaker.TABKEY00"]["note"],
        ""
    );

    rt.block_on(fake.set_sound(vec![]));
    eventually(LONG_WAIT, || sound(&core)["nodes"] == json!({}));
}

#[test]
fn playing_on_several_is_set_through_the_service_and_two_make_one() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, State::default()));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || sound(&core)["present"] == true);
    let mut ui = core.client(Role::Ui);

    let sinks = json!(["alsa_output.laptop", "mars-link.speaker.TABKEY00"]);
    ui.call(
        "link.together",
        json!({"sinks": sinks, "description": "Speakers + Tab"}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        sound(&core)["together"],
        json!({"sinks": sinks, "description": "Speakers + Tab"})
    );

    ui.call(
        "link.together",
        json!({"sinks": ["alsa_output.laptop"], "description": "Speakers"}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(sound(&core)["together"], Value::Null);

    let refused = ui
        .call("link.together", json!({"sinks": "a"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
    assert_eq!(
        fake.calls(),
        [
            "SetTogether alsa_output.laptop,mars-link.speaker.TABKEY00 Speakers + Tab",
            "SetTogether alsa_output.laptop Speakers"
        ]
    );
}

fn qr_rows(state: &Value) -> Vec<Value> {
    state.as_array().unwrap().clone()
}

#[test]
fn setup_shows_its_network_redraws_the_code_and_closes_with_the_window() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(
        &bus.address,
        State {
            app: true,
            ..State::default()
        },
    ));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["setup"]["state"] == "off");
    let mut ui = core.client(Role::Ui);

    ui.call("link.setup", json!({})).unwrap().unwrap();
    let first_code = qr_rows(&link(&core)["pairing"]["rows"]);
    assert!(first_code.len() >= 21, "a QR code has at least 21 rows");

    let on = SetupReport {
        state: "on".into(),
        ssid: "mars-link setup 1ac32".into(),
        password: "abcdefghjkmn".into(),
        wifi_qr: "WIFI:T:WPA;S:mars-link setup 1ac32;P:abcdefghjkmn;;".into(),
        phones: 1,
        sent: 512,
        total: 1024,
        closes_at: 1_800_000_000,
        ..SetupReport::default()
    };
    rt.block_on(fake.report_setup(&on));
    eventually(LONG_WAIT, || {
        link(&core)["setup"]["rows"]
            .as_array()
            .is_some_and(|rows| rows.len() >= 21)
    });
    let setup = link(&core)["setup"].clone();
    assert_eq!(
        (
            &setup["state"],
            &setup["ssid"],
            &setup["phones"],
            &setup["sent"]
        ),
        (
            &json!("on"),
            &json!("mars-link setup 1ac32"),
            &json!(1),
            &json!(512)
        )
    );

    rt.block_on(fake.change_code("mars-link:1:the-same-window-with-the-group-in-it"));
    eventually(LONG_WAIT, || {
        qr_rows(&link(&core)["pairing"]["rows"]) != first_code
    });

    ui.call("link.cancel", json!({})).unwrap().unwrap();
    assert!(link(&core)["pairing"].is_null());
    eventually(LONG_WAIT, || fake.calls().len() == 3);
    let mut calls = fake.calls();
    calls.sort();
    assert_eq!(calls, ["CancelPairing", "StartSetup", "StopSetup"]);
}

#[test]
fn a_late_answer_to_a_setup_called_off_leaves_the_pairing_opened_after_it() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let answers_on = Arc::new(Notify::new());
    let fake = rt.block_on(Fake::start(
        &bus.address,
        State {
            app: true,
            setup_answers_on: Some(Arc::clone(&answers_on)),
            ..State::default()
        },
    ));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["setup"]["state"] == "off");
    let mut ui = core.client(Role::Ui);

    ui.fire("link.setup", json!({})).unwrap();
    eventually(LONG_WAIT, || fake.calls() == ["StartSetup"]);
    ui.call("link.cancel", json!({})).unwrap().unwrap();
    ui.fire("link.pair", json!({})).unwrap();
    eventually(LONG_WAIT, || !link(&core)["pairing"].is_null());
    answers_on.notify_one();

    eventually(LONG_WAIT, || {
        ["CancelPairing", "StartPairing"]
            .iter()
            .all(|call| fake.calls().iter().any(|made| made == call))
    });
    assert_eq!(fake.calls().last().unwrap(), "StartPairing");
    eventually(LONG_WAIT, || {
        link(&core)["pairing"]["closes_at"] == CLOSES_AT
    });
    assert_eq!(link(&core)["pairing"]["ended"], "");
}

#[test]
fn a_dead_direct_group_is_reported_and_a_healthy_or_stopped_one_is_not() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(
        &bus.address,
        State {
            group: ("on".into(), String::new()),
            ..State::default()
        },
    ));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["group"]["state"] == "on");

    rt.block_on(fake.report_group("error", "Wi-Fi region unknown (channel 149)"));
    eventually(LONG_WAIT, || link(&core)["group"]["state"] == "error");
    assert_eq!(
        link(&core)["group"]["detail"],
        "Wi-Fi region unknown (channel 149)"
    );

    rt.block_on(fake.report_group("", ""));
    eventually(LONG_WAIT, || link(&core)["group"].is_null());
}

#[test]
fn setup_without_the_app_says_so_and_opens_nothing() {
    let bus = Bus::start(BusKind::Session);
    let rt = runtime();
    let fake = rt.block_on(Fake::start(&bus.address, State::default()));
    let core = link_core(&bus);
    eventually(LONG_WAIT, || link(&core)["present"] == true);
    let mut ui = core.client(Role::Ui);

    let refused = ui.call("link.setup", json!({})).unwrap().unwrap_err();
    assert_eq!(
        (refused.code.as_str(), refused.msg.as_str()),
        ("failed", NO_APP)
    );
    assert!(link(&core)["pairing"].is_null());
    ui.call("link.setup_stop", json!({})).unwrap().unwrap();
    assert_eq!(fake.calls(), ["StartSetup", "StopSetup"]);
}
