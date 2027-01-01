#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]
#![expect(
    clippy::used_underscore_binding,
    reason = "zbus's interface macro passes on the fake's arguments it ignores"
)]

pub mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::{env, fs, process};

use common::demo::Follow;
use common::{Bus, BusKind, Core, LONG_WAIT, eventually, snap};
use mars_core_proto::Role;
use serde_json::{Value, json};
use zbus::zvariant::{OwnedValue, Value as BusValue};

type Log = Arc<Mutex<Vec<String>>>;
type Dict = HashMap<String, OwnedValue>;

struct Fake {
    log: Log,
    state: String,
    unread: u32,
    account: String,
    pairing_code: String,
    call: Dict,
    chat: Dict,
    messages: Vec<Dict>,
}

fn copied(dict: &Dict) -> Dict {
    dict.iter()
        .map(|(k, v)| (k.clone(), v.try_clone().unwrap()))
        .collect()
}

#[zbus::interface(name = "org.mars.Inbox1")]
impl Fake {
    fn send_text(&self, _chat: &str, _text: &str, _reply_to: &str, _preview: bool) -> String {
        self.log.lock().unwrap().push("SendText".into());
        String::new()
    }
    fn mark_read(&self, _chat: &str) {
        self.log.lock().unwrap().push("MarkRead".into());
    }
    fn viewing(&self, _chat: &str) {
        self.log.lock().unwrap().push("Viewing".into());
    }
    fn list_chats(&self, _limit: u32, _search: &str) -> Vec<(String, String)> {
        self.log.lock().unwrap().push("ListChats".into());
        Vec::new()
    }
    fn logout(&self) {
        self.log.lock().unwrap().push("Logout".into());
    }
    fn get_chat(&self, _chat: &str) -> Dict {
        self.log.lock().unwrap().push("GetChat".into());
        copied(&self.chat)
    }
    fn list_messages(&self, _chat: &str, _before: i64, _limit: u32) -> Vec<Dict> {
        self.log.lock().unwrap().push("ListMessages".into());
        self.messages.iter().map(copied).collect()
    }
    fn sign_in(&self, _address: &str, _password: &str) {
        self.log.lock().unwrap().push("SignIn".into());
    }
    #[zbus(property)]
    fn state(&self) -> String {
        self.state.clone()
    }
    #[zbus(property)]
    fn unread(&self) -> u32 {
        self.unread
    }
    #[zbus(property)]
    fn pairing_code(&self) -> String {
        self.pairing_code.clone()
    }
    #[zbus(property)]
    fn account(&self) -> String {
        self.account.clone()
    }
    #[zbus(property)]
    fn call(&self) -> Dict {
        copied(&self.call)
    }
}

fn fake(log: &Log, state: &str, unread: u32, account: &str) -> Fake {
    Fake {
        log: Arc::clone(log),
        state: state.into(),
        unread,
        account: account.into(),
        pairing_code: String::new(),
        call: HashMap::new(),
        chat: HashMap::new(),
        messages: Vec::new(),
    }
}

async fn serve(address: &str, name: &str, fake: Fake) -> zbus::Connection {
    zbus::connection::Builder::address(address)
        .unwrap()
        .name(name.to_string())
        .unwrap()
        .serve_at("/org/mars/Inbox", fake)
        .unwrap()
        .build()
        .await
        .unwrap()
}

#[test]
fn services_and_the_bar_icon_read_only() {
    let bus = Bus::start(BusKind::Session);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let log: Log = Arc::default();
    let chat = rt.block_on(serve(
        &bus.address,
        "org.mars.Inbox.Chat",
        fake(&log, "connected", 2, "someone.example"),
    ));
    let core = Core::start_with(
        &["--modules", "inbox", "--observe"],
        &[("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str())],
    );

    eventually(LONG_WAIT, || {
        snap(&core.socket(), "inbox.bar")["unread"] == 2
    });
    let rows = snap(&core.socket(), "inbox.services");
    assert_eq!(rows[0]["id"], "Chat");
    assert_eq!(
        (rows[0]["state"].clone(), rows[0]["account"].clone()),
        (json!("connected"), json!("someone.example"))
    );
    assert_eq!(
        snap(&core.socket(), "inbox.bar")["tooltip"],
        "Chat: 2 unread"
    );
    assert_eq!(snap(&core.socket(), "inbox.call"), json!({"on": false}));

    call_rings_and_unread_clears(&rt, &chat);
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "inbox.bar")["state"] == "quiet"
    });
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "inbox.call")["service"] == "Chat"
    });
    assert_eq!(snap(&core.socket(), "inbox.call")["name"], "A Person");

    let demo = rt.block_on(serve(
        &bus.address,
        "org.mars.Inbox.Demo",
        fake(&log, "pairing", 0, "someone.example"),
    ));
    a_second_daemon_comes_and_the_first_goes(&core, chat);
    every_acting_command_is_denied(&core);
    drop(core);
    drop(demo);
    let called = log.lock().unwrap().clone();
    assert!(
        called.iter().all(|m| m == "ListChats"),
        "core called {called:?}"
    );
}

fn call_rings_and_unread_clears(rt: &tokio::runtime::Runtime, chat: &zbus::Connection) {
    rt.block_on(async {
        let iface = chat
            .object_server()
            .interface::<_, Fake>("/org/mars/Inbox")
            .await
            .unwrap();
        let mut f = iface.get_mut().await;
        f.unread = 0;
        f.unread_changed(iface.signal_emitter()).await.unwrap();
        f.call.insert(
            "id".into(),
            OwnedValue::try_from(zbus::zvariant::Value::from("c1")).unwrap(),
        );
        f.call.insert(
            "name".into(),
            OwnedValue::try_from(zbus::zvariant::Value::from("A Person")).unwrap(),
        );
        f.call_changed(iface.signal_emitter()).await.unwrap();
    });
}

fn a_second_daemon_comes_and_the_first_goes(core: &Core, chat: zbus::Connection) {
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "inbox.services")
            .as_array()
            .is_some_and(|a| a.len() == 2)
    });
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "inbox.bar")["tooltip"]
            == "Chat: nothing unread\nDemo: waiting to be linked"
    });
    drop(chat);
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "inbox.services")
            .as_array()
            .is_some_and(|a| a.len() == 1)
    });
    assert_eq!(snap(&core.socket(), "inbox.bar")["state"], "away");
}

fn every_acting_command_is_denied(core: &Core) {
    let mut ui = core.client(Role::Ui);
    for verb in [
        "inbox.send",
        "inbox.read",
        "inbox.viewing",
        "inbox.call_method",
    ] {
        assert_eq!(
            ui.call(verb, json!({"service": "Demo"}))
                .unwrap()
                .unwrap_err()
                .code,
            "denied",
            "{verb}"
        );
    }
}

#[test]
fn two_accounts_of_one_app_are_told_apart() {
    let bus = Bus::start(BusKind::Session);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let home = env::temp_dir().join(format!("mars-core-test-home-{}", process::id()));
    let prefix = home.join("prefix");
    fs::create_dir_all(prefix.join("bin")).unwrap();
    fs::write(prefix.join("bin/mars-inbox"), "").unwrap();
    let log: Log = Arc::default();
    let _first = rt.block_on(serve(
        &bus.address,
        "org.mars.Inbox.WhatsApp",
        fake(&log, "connected", 2, "+1 555 0100"),
    ));
    let _second = rt.block_on(serve(
        &bus.address,
        "org.mars.Inbox.WhatsApp2",
        fake(&log, "connected", 0, "+1 555 0199"),
    ));
    let core = Core::start_with(
        &["--modules", "inbox", "--observe"],
        &[
            ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
            ("HOME", home.to_str().unwrap()),
            ("MARS_PREFIX", prefix.to_str().unwrap()),
        ],
    );

    eventually(LONG_WAIT, || {
        snap(&core.socket(), "inbox.bar")["tooltip"]
            == "WhatsApp · +1 555 0100: 2 unread\nWhatsApp · +1 555 0199: nothing unread"
    });
    the_switcher_names_each_by_its_account(&core);
    the_accounts_page_offers_a_third(&core);
    drop(core);
    fs::remove_dir_all(&home).unwrap();
}

fn the_switcher_names_each_by_its_account(core: &Core) {
    let views = snap(&core.socket(), "inbox.overview")["views"].clone();
    let names: Vec<&str> = views
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|view| view["name"].as_str())
        .collect();
    assert_eq!(
        names,
        [
            "For you",
            "All",
            "WhatsApp · +1 555 0100",
            "WhatsApp · +1 555 0199"
        ]
    );
    assert_eq!(views[3]["glyph"], views[4]["glyph"]);
}

fn the_accounts_page_offers_a_third(core: &Core) {
    let accounts = snap(&core.socket(), "inbox.accounts");
    let rows: Vec<(&str, &str, &str)> = accounts["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["name"].as_str().unwrap(),
                row["unit"].as_str().unwrap(),
                row["title"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("WhatsApp", "whatsapp", "WhatsApp"),
            ("WhatsApp2", "whatsapp2", "WhatsApp")
        ]
    );
    let addable: Vec<(&str, bool)> = accounts["addable"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["unit"].as_str().unwrap(),
                row["another"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        addable,
        [
            ("whatsapp3", true),
            ("telegram", false),
            ("gmail", false),
            ("slack", false)
        ]
    );
}

const MAIL_THREAD: &str = "7001";
const MAIL_ROWS: &str = "inbox.thread/Gmail/7001";
const MAIL_CHAT: &str = "inbox.chat/Gmail/7001";
const ADDRESS: &str = "you@example.com";
const APP_PASSWORD: &str = "abcd efgh ijkl mnop";

fn bus_value<'v>(value: impl Into<BusValue<'v>>) -> OwnedValue {
    OwnedValue::try_from(value.into()).unwrap()
}

fn dict(fields: Vec<(&str, OwnedValue)>) -> Dict {
    fields
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}

fn mail_thread() -> Dict {
    dict(vec![
        ("id", bus_value(MAIL_THREAD)),
        ("kind", bus_value("mail")),
        ("group", bus_value(true)),
        ("name", bus_value("Quarterly numbers")),
    ])
}

fn plain_mail() -> Dict {
    dict(vec![
        ("id", bus_value("<a1@example.com>")),
        ("kind", bus_value("mail")),
        ("sender", bus_value("alice@example.com")),
        ("name", bus_value("Alice")),
        ("me", bus_value(false)),
        ("ts", bus_value(1_794_729_600_i64)),
        (
            "text",
            bus_value("Figures *attached* <see> https://example.com/q3\nThanks"),
        ),
        ("title", bus_value("Quarterly numbers")),
        ("starred", bus_value(true)),
        ("status", bus_value(0_u32)),
        ("html", bus_value("")),
        (
            "to",
            bus_value(vec![
                "You <you@example.com>",
                "Alice Jones <alice@example.com>",
                "frank@example.com",
            ]),
        ),
        ("cc", bus_value(vec!["Bo <bo@example.com>"])),
        (
            "attachments",
            bus_value(vec![(
                "q3.pdf".to_string(),
                "application/pdf".to_string(),
                245_000_u64,
            )]),
        ),
    ])
}

fn rich_mail() -> Dict {
    let mut mail = plain_mail();
    mail.insert("id".into(), bus_value("<a2@example.com>"));
    mail.insert("html".into(), bus_value("<p>Figures <b>attached</b></p>"));
    mail.insert("cc".into(), bus_value(Vec::<String>::new()));
    mail.insert(
        "attachments".into(),
        bus_value(Vec::<(String, String, u64)>::new()),
    );
    mail
}

#[test]
fn gmail_signs_in_and_shows_mail_read_only() {
    let bus = Bus::start(BusKind::Session);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let home = env::temp_dir().join(format!("mars-core-test-gmail-{}", process::id()));
    let prefix = home.join("prefix");
    fs::create_dir_all(prefix.join("bin")).unwrap();
    fs::write(prefix.join("bin/mars-inbox"), "").unwrap();
    let log: Log = Arc::default();
    let mut gmail = fake(&log, "sign-in", 0, "");
    gmail.pairing_code = ADDRESS.into();
    gmail.chat = mail_thread();
    gmail.messages = vec![plain_mail(), rich_mail()];
    let gmail = rt.block_on(serve(&bus.address, "org.mars.Inbox.Gmail", gmail));
    let core = Core::start_with(
        &["--modules", "inbox", "--observe"],
        &[
            ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
            ("HOME", home.to_str().unwrap()),
            ("MARS_PREFIX", prefix.to_str().unwrap()),
            ("MARS_CORE_LOG", "info,mars_core::cmd=debug"),
        ],
    );

    eventually(LONG_WAIT, || {
        snap(&core.socket(), "inbox.accounts")["accounts"][0]["ask"] == "sign_in"
    });
    the_sign_in_row_says_what_to_do(&core);
    the_app_password_never_reaches_the_log(&core);
    signed_in(&rt, &gmail);
    a_mail_rows_carry_the_mail(&core);
    replying_and_opening_mail_are_denied(&core);
    drop(core);
    drop(gmail);
    fs::remove_dir_all(&home).unwrap();
    let called = log.lock().unwrap().clone();
    assert!(
        called
            .iter()
            .all(|m| ["ListChats", "GetChat", "ListMessages"].contains(&m.as_str())),
        "core called {called:?}"
    );
}

fn the_sign_in_row_says_what_to_do(core: &Core) {
    let accounts = snap(&core.socket(), "inbox.accounts");
    let row = &accounts["accounts"][0];
    assert_eq!(
        (
            row["hint"].clone(),
            row["word"].clone(),
            row["sub"].clone(),
            row["trail"].clone()
        ),
        (
            json!(ADDRESS),
            json!("Needs signing in"),
            json!("Not signed in yet"),
            json!("")
        )
    );
    assert_eq!(row["steps"].as_array().unwrap().len(), 3);
    assert_eq!(row["linked_by_phone"], false);
    let gmail_addable = accounts["addable"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "Gmail")
        .cloned()
        .unwrap();
    assert_eq!(
        (gmail_addable["unit"].clone(), gmail_addable["sub"].clone()),
        (
            json!("gmail2"),
            json!("Sign in to another account with an app password")
        )
    );
    assert_eq!(
        snap(&core.socket(), "inbox.bar")["tooltip"],
        "Gmail: waiting to be linked"
    );
}

fn the_app_password_never_reaches_the_log(core: &Core) {
    let mut ui = core.client(Role::Ui);
    let refused = ui
        .call(
            "inbox.account_sign_in",
            json!({"service": "Gmail", "address": ADDRESS, "password": APP_PASSWORD}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "denied");
    let said = core.log();
    assert!(said.contains("inbox.account_sign_in"), "{said}");
    assert!(said.contains("<redacted>"), "{said}");
    assert!(!said.contains(APP_PASSWORD), "the password reached the log");
}

fn signed_in(rt: &tokio::runtime::Runtime, gmail: &zbus::Connection) {
    rt.block_on(async {
        let iface = gmail
            .object_server()
            .interface::<_, Fake>("/org/mars/Inbox")
            .await
            .unwrap();
        let mut f = iface.get_mut().await;
        f.state = "connected".into();
        f.account = ADDRESS.into();
        f.state_changed(iface.signal_emitter()).await.unwrap();
        f.account_changed(iface.signal_emitter()).await.unwrap();
    });
}

fn a_mail_rows_carry_the_mail(core: &Core) {
    let mut ui = Follow::new(core, Role::Ui, &[MAIL_ROWS, MAIL_CHAT]);
    ui.until(10, "mail", |f| {
        f.row(MAIL_ROWS, "<a2@example.com>").is_object()
    });
    assert_eq!(ui.get(MAIL_CHAT)["chat"]["kind"], "mail");
    let plain = ui.row(MAIL_ROWS, "<a1@example.com>")["mail"].clone();
    assert_eq!(
        plain,
        json!({
            "subject": "Quarterly numbers",
            "from": "Alice",
            "address": "alice@example.com",
            "to": "me, Alice Jones, frank@example.com",
            "cc": "Bo",
            "when": plain["when"].clone(),
            "rich": "Figures *attached* &lt;see&gt; \
                     <a href=\"https://example.com/q3\">https://example.com/q3</a><br>Thanks",
            "attachments": [{"index": 0, "name": "q3.pdf", "size": 245_000, "glyph": "\u{F0226}"}],
            "starred": true,
            "original": false,
            "quote": "",
        })
    );
    assert!(!plain["when"].as_str().unwrap().is_empty());
    let rich = ui.row(MAIL_ROWS, "<a2@example.com>")["mail"].clone();
    assert_eq!(
        (
            rich["rich"].clone(),
            rich["original"].clone(),
            rich["attachments"].clone(),
            rich["cc"].clone()
        ),
        (
            json!("<p>Figures <b>attached</b></p>"),
            json!(true),
            json!([]),
            json!("")
        )
    );
}

fn replying_and_opening_mail_are_denied(core: &Core) {
    let mut ui = core.client(Role::Ui);
    let message = "<a1@example.com>";
    for (verb, args) in [
        (
            "inbox.reply",
            json!({"service": "Gmail", "chat": MAIL_THREAD, "message": message,
                   "text": "Thanks", "everyone": true, "files": []}),
        ),
        (
            "inbox.attachment",
            json!({"service": "Gmail", "chat": MAIL_THREAD, "message": message, "index": 0}),
        ),
        (
            "inbox.original",
            json!({"service": "Gmail", "chat": MAIL_THREAD, "message": message}),
        ),
    ] {
        let refused = ui.call(verb, args).unwrap().unwrap_err();
        assert_eq!(refused.code, "denied", "{verb}");
    }
    let unchanged: Value = snap(&core.socket(), MAIL_ROWS);
    assert!(
        unchanged
            .as_array()
            .unwrap()
            .iter()
            .all(|row| !row["id"].as_str().unwrap().starts_with("sending-")),
        "a denied reply left a row"
    );
}
