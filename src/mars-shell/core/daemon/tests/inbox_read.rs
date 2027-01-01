#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::HashSet;
use std::time::Duration;

use common::Core;
use common::demo::{Follow, MethodCall, Setup, whatsapp};
use mars_core_proto::Role;
use mars_core_proto::client::CallError;
use serde_json::{Value, json};

const READ: [&str; 16] = [
    "ListChats",
    "ListArchived",
    "Members",
    "GetChat",
    "ListMessages",
    "ListAround",
    "LinkPreview",
    "Search",
    "Starred",
    "Pins",
    "MessageInfo",
    "ChatInfo",
    "Topics",
    "Folders",
    "ListFolder",
    "MutedStatuses",
];

const THREAD: &str = "inbox.thread/Demo/alice@demo";
const CHAT: &str = "inbox.chat/Demo/alice@demo";

const STATUS_LOAD_SETTLE: Duration = Duration::from_millis(300);
const FETCH_WOULD_HAVE_COME: Duration = Duration::from_millis(500);
const PEEK_OF_TWO: &str = "inbox.chats/peek/2";
const SEARCH: &str = "inbox.chats/all/80/search/al";
const PEEK_ORDER: [&str; 4] = [
    "Demo/alice@demo",
    "Demo/trek@demo",
    "Demo/bo@demo",
    "Demo/mum@demo",
];

fn check_chat_lists(ui: &mut Follow) {
    ui.until(10, "recent", |f| f.ids("inbox.recent").len() == 4);
    ui.until(10, "peek", |f| f.ids("inbox.chats/peek") == PEEK_ORDER);
    let alice = ui.row("inbox.chats/peek", "Demo/alice@demo");
    assert_eq!(
        (
            alice["chat"].clone(),
            alice["count"].clone(),
            alice["line"].clone()
        ),
        (
            json!("alice@demo"),
            json!("2"),
            json!("Are we still on for Saturday?")
        )
    );
    assert_eq!(
        ui.row("inbox.chats/peek", "Demo/bo@demo")["line"],
        "You: Photo: the receipt"
    );
    ui.until(10, "for you", |f| {
        f.ids("inbox.chats/you") == ["#heading/Waiting for you", "Demo/alice@demo", "#vacancy"]
    });
    assert_eq!(
        ui.row("inbox.chats/you", "#vacancy")["text"],
        "\n1 other chat has something unread, in All."
    );
    ui.until(10, "all", |f| f.ids("inbox.chats/all/80") == PEEK_ORDER);
}

fn check_peek_says_when_more_exist(ui: &mut Follow) {
    ui.client.sub(&[PEEK_OF_TWO]).unwrap().unwrap();
    ui.until(5, "the peek's two newest", |f| {
        f.ids(PEEK_OF_TWO) == [PEEK_ORDER[0], PEEK_ORDER[1], "#more"]
    });
    ui.client.unsub(&[PEEK_OF_TWO]).unwrap();
}

fn check_search_and_archive(ui: &mut Follow) {
    ui.client
        .sub(&[SEARCH, "inbox.chats/you/80/archived"])
        .unwrap()
        .unwrap();
    ui.until(5, "search", |f| f.ids(SEARCH) == ["Demo/alice@demo"]);
    ui.until(5, "archived", |f| {
        f.ids("inbox.chats/you/80/archived") == ["#vacancy"]
    });
    assert_eq!(
        ui.row("inbox.chats/you/80/archived", "#vacancy")["text"],
        "Nothing found."
    );
}

fn check_conversation(ui: &mut Follow) {
    ui.until(10, "thread", |f| f.ids(THREAD).len() == 11);
    assert_eq!(
        ui.ids(THREAD),
        [
            "#day/1", "m1", "m2", "m3", "#day/2", "m4", "m5", "m6", "#unread", "m7", "m8"
        ],
        "{}",
        ui.get(THREAD)
    );
    assert_eq!(ui.row(THREAD, "#day/1")["text"], "Yesterday");
    assert_eq!(ui.row(THREAD, "#unread")["text"], "2 unread messages");
    assert_eq!(
        (
            ui.row(THREAD, "m2")["run"].clone(),
            ui.row(THREAD, "m6")["run"].clone()
        ),
        (json!(false), json!(true))
    );
    ui.until(5, "chat state", |f| f.get(CHAT)["loading"] == false);
    assert_eq!(
        (
            ui.get(CHAT)["more"].clone(),
            ui.get(CHAT)["about"].clone(),
            ui.get(CHAT)["calls"].clone()
        ),
        (json!(false), json!(""), json!(false))
    );
}

fn last_text_is(f: &Follow, text: &str) -> bool {
    f.get(THREAD)
        .as_array()
        .is_some_and(|a| a.last().unwrap()["text"] == text)
}

fn check_demo_signals(ui: &mut Follow, setup: &Setup) {
    setup.demo_does("message");
    ui.until(5, "new message", |f| {
        last_text_is(f, "And bring the good coffee ☕")
    });
    ui.until(5, "peek count", |f| {
        f.row("inbox.chats/peek", "Demo/alice@demo")["count"] == "3"
    });
    ui.until(5, "the found chat's newest message", |f| {
        let found = f.row(SEARCH, "Demo/alice@demo");
        found["line"] == "And bring the good coffee ☕" && found["count"] == "3"
    });
    setup.demo_does("typing");
    ui.until(5, "typing", |f| {
        f.get(CHAT)["about"] == "typing…" && f.ids(THREAD).last().is_some_and(|i| i == "#typing")
    });
    setup.demo_does("idle");
    ui.until(5, "idle", |f| {
        f.get(CHAT)["about"] == "" && f.ids(THREAD).last().is_some_and(|i| i != "#typing")
    });
    setup.demo_does("edit");
    ui.until(5, "edit", |f| {
        last_text_is(f, "And bring the good coffee ☕ (edited)")
    });
    let go_to = json!({"service": "Demo", "chat": "alice@demo", "message": "gone"});
    assert_eq!(
        ui.client.call("inbox.go_to", go_to).unwrap().unwrap(),
        json!({"asked": true})
    );
    ui.until(5, "not found", |f| f.get(CHAT)["not_found"] == "gone");
    let n = ui.ids(THREAD).len();
    setup.demo_does("delete");
    ui.until(5, "delete", |f| f.ids(THREAD).len() == n - 1);
    ui.until(8, "recent again", |f| {
        f.row("inbox.recent", "Demo/alice@demo")["last"] == "And bring the good coffee ☕"
    });
    assert_eq!(
        ui.client
            .call(
                "inbox.more",
                json!({"service": "Demo", "chat": "alice@demo"})
            )
            .unwrap()
            .unwrap(),
        json!({"asked": false})
    );
}

fn check_status(ui: &mut Follow, setup: &Setup) -> zbus::Connection {
    ui.client
        .call("ui.shown", json!({"surfaces": ["messages"]}))
        .unwrap()
        .unwrap();
    std::thread::sleep(STATUS_LOAD_SETTLE);
    ui.until(1, "no status", |f| f.ids("inbox.status").is_empty());
    let whatsapp = setup.rt.block_on(whatsapp(&setup.bus.address));
    ui.until(5, "status", |f| {
        f.ids("inbox.status") == ["WhatsApp/", "WhatsApp/alice@x", "WhatsApp/bo@x"]
            && f.row("inbox.status", "WhatsApp/alice@x")["name"] == "Alice S."
    });
    let a = ui.row("inbox.status", "WhatsApp/alice@x");
    assert_eq!(
        (a["name"].clone(), a["unseen"].clone(), a["short"].clone()),
        (json!("Alice S."), json!(true), json!("Alice"))
    );
    assert_eq!(ui.row("inbox.status", "WhatsApp/bo@x")["muted"], true);
    assert_eq!(ui.row("inbox.status", "WhatsApp/")["text_posts"], true);
    assert_eq!(
        ui.row("inbox.status", "WhatsApp/alice@x").get("text_posts"),
        None
    );
    assert!(
        ui.row("inbox.status", "WhatsApp/")["tooltip"]
            .as_str()
            .unwrap()
            .starts_with("My status · ")
    );
    whatsapp
}

fn call_method(ui: &mut Follow, method: &str, args: &Value) -> Result<Value, CallError> {
    ui.client
        .call(
            "inbox.call_method",
            json!({"service": "Demo", "method": method, "args": args}),
        )
        .unwrap()
}

fn check_passthrough(ui: &mut Follow) {
    let got = call_method(ui, "ListChats", &json!([2, ""])).unwrap();
    assert_eq!(got["result"].as_array().map(Vec::len), Some(2));
    let got = call_method(ui, "Members", &json!(["trek@demo"])).unwrap();
    assert_eq!(
        got["result"],
        json!([["dev@demo", "Dev"], ["grace@demo", "Grace Evans"]])
    );
    for (method, args) in [
        ("SendText", json!(["alice@demo", "hi", "", true])),
        ("MarkRead", json!(["alice@demo"])),
        ("Logout", json!([])),
    ] {
        let e = call_method(ui, method, &args).unwrap_err();
        assert_eq!(e.code, "denied", "{method}");
    }
    let e = call_method(ui, "ListChats", &json!(["x"])).unwrap_err();
    assert_eq!(e.code, "failed");
    assert_eq!(
        ui.client
            .call("inbox.send", json!({"service": "Demo"}))
            .unwrap()
            .unwrap_err()
            .code,
        "denied"
    );
}

#[test]
fn chats_threads_and_status_from_the_demo_daemon_read_only() {
    let mut setup = Setup::start();
    let driver_name = setup.driver.unique_name().unwrap().to_string();
    let core = Core::start_with(
        &["--modules", "inbox", "--observe"],
        &[("DBUS_SESSION_BUS_ADDRESS", setup.bus.address.as_str())],
    );
    let mut ui = Follow::new(
        &core,
        Role::Ui,
        &[
            "inbox.recent",
            "inbox.chats/peek",
            "inbox.chats/you",
            "inbox.chats/all/80",
            THREAD,
            CHAT,
            "inbox.status",
            "inbox.overview",
        ],
    );
    check_chat_lists(&mut ui);
    check_peek_says_when_more_exist(&mut ui);
    check_search_and_archive(&mut ui);
    check_conversation(&mut ui);
    check_demo_signals(&mut ui, &setup);
    let _whatsapp = check_status(&mut ui, &setup);
    check_passthrough(&mut ui);
    ui.client.unsub(&["inbox.chats/peek"]).unwrap();
    drop(ui);
    drop(core);
    let made: Vec<MethodCall> = setup
        .stop_demo_and_take_calls()
        .into_iter()
        .filter(|call| call.sender != driver_name)
        .collect();
    let methods: HashSet<&str> = made.iter().map(|call| call.member.as_str()).collect();
    for m in &methods {
        assert!(
            READ.contains(m) || *m == "GetAll",
            "core called {m}: {made:?}"
        );
    }
    for m in ["ListChats", "GetChat", "ListMessages", "Pins", "GetAll"] {
        assert!(methods.contains(m), "{m} wasn't called: {methods:?}");
    }
}

#[test]
fn a_dev_core_never_fetches() {
    let mut setup = Setup::start();
    let core = Core::start_with(
        &["--modules", "inbox", "--observe"],
        &[("DBUS_SESSION_BUS_ADDRESS", setup.bus.address.as_str())],
    );
    let mut ui = Follow::new(&core, Role::Ui, &[THREAD, "inbox.chats/peek"]);
    ui.until(10, "thread", |f| f.ids(THREAD).len() == 11);
    std::thread::sleep(FETCH_WOULD_HAVE_COME);
    assert_eq!(ui.row(THREAD, "m4")["media"], "");
    let e = call_method(&mut ui, "Media", &json!(["alice@demo", "m4"])).unwrap_err();
    assert_eq!(e.code, "denied");
    assert!(call_method(&mut ui, "Pins", &json!(["alice@demo"])).is_ok());
    drop(ui);
    drop(core);
    let methods: HashSet<String> = setup
        .stop_demo_and_take_calls()
        .into_iter()
        .map(|call| call.member)
        .filter(|m| m != "Demo")
        .collect();
    for m in &methods {
        assert!(
            READ.contains(&m.as_str()) || m == "GetAll",
            "a dev core called {m}"
        );
    }
}
