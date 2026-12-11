#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::process;
use std::time::Duration;

use common::{Core, LONG_WAIT, eventually, snap};
use mars_core_proto::client::{CallError, Client};
use mars_core_proto::{FromCore, Role, ToCore};
use serde_json::{Value, json};

const PINENTRY: [&str; 2] = ["--modules", "pinentry"];
const PASSPHRASE: &str = "correct horse battery staple";
const QUIET_FOR: Duration = Duration::from_millis(300);
const ASKED: &str = "asked";

fn begin(client: &mut Client) -> Result<Value, CallError> {
    client
        .call("pinentry.begin", json!({"pid": process::id()}))
        .unwrap()
}

fn begun(core: &Core) -> Client {
    let mut client = core.client(Role::Ctl);
    begin(&mut client).unwrap();
    client
}

fn ask(client: &mut Client, args: Value) {
    client
        .send(&ToCore::Cmd {
            id: Some(ASKED.into()),
            verb: "pinentry.ask".into(),
            args,
        })
        .unwrap();
}

fn ask_passphrase(client: &mut Client, description: &str) {
    ask(
        client,
        json!({"kind": "passphrase", "description": description, "prompt": "Passphrase:"}),
    );
}

fn reply(client: &mut Client) -> Result<Value, String> {
    let reply = client
        .wait_for(LONG_WAIT, |msg| match msg {
            FromCore::Ok { id, .. } | FromCore::Err { id: Some(id), .. } => id == ASKED,
            _ => false,
        })
        .expect("the ask is answered in time");
    match reply {
        FromCore::Ok { data, .. } => Ok(data.into_owned()),
        FromCore::Err { code, .. } => Err(code.into_owned()),
        other => panic!("{other:?}"),
    }
}

fn rows(core: &Core) -> Vec<Value> {
    snap(&core.socket(), "prompts").as_array().unwrap().clone()
}

#[track_caller]
fn row_when(core: &Core, wanted: impl Fn(&Value) -> bool) -> Value {
    let mut found = Value::Null;
    eventually(LONG_WAIT, || {
        found = rows(core)
            .into_iter()
            .find(|row| wanted(row))
            .unwrap_or_default();
        !found.is_null()
    });
    found
}

#[track_caller]
fn asking(core: &Core) -> Value {
    row_when(core, |row| row["phase"] == "asking")
}

#[track_caller]
fn no_row_left(core: &Core) {
    eventually(LONG_WAIT, || rows(core).is_empty());
}

fn answer(ui: &mut Client, row: &Value, text: &str) -> Result<Value, CallError> {
    ui.call("prompt.answer", json!({"id": row["id"], "text": text}))
        .unwrap()
}

fn cancel(ui: &mut Client, row: &Value) {
    ui.call("prompt.cancel", json!({"id": row["id"]}))
        .unwrap()
        .unwrap();
}

#[test]
fn it_begins_only_with_a_ui_and_where_it_may_act() {
    let core = Core::start(&PINENTRY);
    let mut asker = core.client(Role::Ctl);
    let refused = begin(&mut asker).unwrap_err();
    assert_eq!(refused.code, "unavailable");
    assert_eq!(refused.msg, "no ui to ask with");
    let _ui = core.client(Role::Ui);
    begin(&mut asker).unwrap();

    let observing = Core::start(&["--modules", "pinentry", "--observe"]);
    let _ui = observing.client(Role::Ui);
    let refused = begin(&mut observing.client(Role::Ctl)).unwrap_err();
    assert_eq!(refused.code, "denied");
}

#[test]
fn a_passphrase_reaches_only_the_client_that_asked() {
    let core = Core::start_with(&PINENTRY, &[("MARS_CORE_LOG", "debug")]);
    let mut ui = core.client(Role::Ui);
    let mut watcher = core.client(Role::Ctl);
    watcher.sub(&["prompts"]).unwrap().unwrap();
    let mut asker = begun(&core);
    ask(
        &mut asker,
        json!({
            "kind": "passphrase", "description": "Unlock the key of\nAlice",
            "prompt": "Passphrase:", "error": null, "ok": "_OK", "cancel": "_Cancel",
            "new": false, "pid": null,
        }),
    );
    let row = asking(&core);
    assert_eq!(row["kind"], "auth");
    assert_eq!(row["source"], "gnupg");
    assert_eq!(row["purpose"], "passphrase");
    assert_eq!(row["message"], "Unlock the key of\nAlice");
    assert_eq!(row["requester"]["pid"], process::id());
    assert!(row["continue"].is_null());
    assert_eq!(row["cancel"], "Cancel");
    assert_eq!(row["ask"], json!({"echo": false, "new": false}));
    assert_eq!(row["confirm"], false);
    assert_eq!(row["failed"], 0);
    answer(&mut ui, &row, PASSPHRASE).unwrap();
    assert_eq!(reply(&mut asker), Ok(json!({"text": PASSPHRASE})));
    let checking = row_when(&core, |row| row["phase"] == "checking");
    assert_eq!(checking["id"], row["id"]);
    asker.call("pinentry.done", json!({})).unwrap().unwrap();
    no_row_left(&core);

    let mut messages = Vec::new();
    while let Some(msg) = watcher.recv_timeout(QUIET_FOR).unwrap() {
        messages.push(msg);
    }
    let heard = format!("{messages:?}");
    assert!(heard.contains("checking"), "{heard}");
    assert!(!heard.contains(PASSPHRASE), "{heard}");
    let log = core.log();
    assert!(log.contains("prompt.answer"), "{log}");
    assert!(!log.contains(PASSPHRASE), "{log}");
}

#[test]
fn a_wrong_passphrase_is_asked_again_in_the_same_row() {
    let core = Core::start(&PINENTRY);
    let mut ui = core.client(Role::Ui);
    let mut asker = begun(&core);
    ask_passphrase(&mut asker, "Unlock");
    let first = asking(&core);
    answer(&mut ui, &first, "wrong").unwrap();
    reply(&mut asker).unwrap();
    ask(
        &mut asker,
        json!({"kind": "passphrase", "error": "Bad Passphrase (try 2 of 3)"}),
    );
    let again = asking(&core);
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["failed"], 1);
    assert_eq!(again["error"], "Bad Passphrase (try 2 of 3)");
    answer(&mut ui, &again, PASSPHRASE).unwrap();
    assert_eq!(reply(&mut asker), Ok(json!({"text": PASSPHRASE})));
    let checking = row_when(&core, |row| row["phase"] == "checking");
    assert_eq!(checking["error"], Value::Null);
}

#[test]
fn a_dismissed_ask_is_canceled_and_its_session_can_ask_again() {
    let core = Core::start(&PINENTRY);
    let mut ui = core.client(Role::Ui);
    let mut asker = begun(&core);
    ask_passphrase(&mut asker, "Unlock");
    cancel(&mut ui, &asking(&core));
    assert_eq!(reply(&mut asker), Err("canceled".into()));
    no_row_left(&core);
    ask_passphrase(&mut asker, "Unlock once more");
    let row = asking(&core);
    assert_eq!(row["message"], "Unlock once more");
    answer(&mut ui, &row, PASSPHRASE).unwrap();
    reply(&mut asker).unwrap();
    ask_passphrase(&mut asker, "Another key");
    asking(&core);
    asker.call("pinentry.done", json!({})).unwrap().unwrap();
    assert_eq!(reply(&mut asker), Err("canceled".into()));
    no_row_left(&core);
}

#[test]
fn a_caller_that_goes_away_takes_its_row_with_it() {
    let core = Core::start(&PINENTRY);
    let mut ui = core.client(Role::Ui);
    let mut asker = begun(&core);
    ask_passphrase(&mut asker, "Unlock");
    let row = asking(&core);
    drop(asker);
    no_row_left(&core);
    let late = answer(&mut ui, &row, PASSPHRASE).unwrap_err();
    assert_eq!(late.code, "not_found");

    let mut asker = begun(&core);
    ask_passphrase(&mut asker, "Unlock");
    let row = asking(&core);
    answer(&mut ui, &row, PASSPHRASE).unwrap();
    reply(&mut asker).unwrap();
    drop(asker);
    no_row_left(&core);
}

#[test]
fn a_confirm_and_a_message_end_with_their_answer() {
    let core = Core::start(&PINENTRY);
    let mut ui = core.client(Role::Ui);
    let mut asker = begun(&core);
    for kind in ["confirm", "message"] {
        ask(&mut asker, json!({"kind": kind, "description": "Delete?"}));
        let row = asking(&core);
        assert_eq!(row["purpose"], kind);
        assert_eq!(row["confirm"], true);
        assert_eq!(row["ask"], Value::Null);
        ui.call("prompt.answer", json!({"id": row["id"]}))
            .unwrap()
            .unwrap();
        assert_eq!(reply(&mut asker), Ok(json!({})));
        no_row_left(&core);
    }
}

#[test]
fn two_sessions_never_mix() {
    let core = Core::start(&PINENTRY);
    let mut ui = core.client(Role::Ui);
    let mut first = begun(&core);
    let mut second = begun(&core);
    ask_passphrase(&mut first, "First");
    ask_passphrase(&mut second, "Second");
    let first_row = row_when(&core, |row| row["message"] == "First");
    let second_row = row_when(&core, |row| row["message"] == "Second");
    answer(&mut ui, &second_row, PASSPHRASE).unwrap();
    assert_eq!(reply(&mut second), Ok(json!({"text": PASSPHRASE})));
    assert!(first.recv_timeout(QUIET_FOR).unwrap().is_none());
    drop(second);
    eventually(LONG_WAIT, || rows(&core).len() == 1);
    assert_eq!(asking(&core)["id"], first_row["id"]);
    cancel(&mut ui, &first_row);
    assert_eq!(reply(&mut first), Err("canceled".into()));
}

#[test]
fn a_callers_text_is_cleaned_and_capped() {
    let core = Core::start(&PINENTRY);
    let _ui = core.client(Role::Ui);
    let mut asker = begun(&core);
    ask(
        &mut asker,
        json!({
            "kind": "passphrase",
            "description": format!("Li\u{202e}ne\u{1b}\nTwo {}", "x".repeat(2000)),
            "error": format!("a\nb\u{2066} {}", "y".repeat(2000)),
            "ok": "Authenticate",
            "cancel": "\u{200f}\n",
        }),
    );
    let row = asking(&core);
    let message = row["message"].as_str().unwrap();
    assert!(message.starts_with("Line\nTwo xx"), "{message}");
    assert_eq!(message.chars().count(), 1000);
    let error = row["error"].as_str().unwrap();
    assert!(error.starts_with("a b yy"), "{error}");
    assert_eq!(error.chars().count(), 200);
    assert_eq!(row["continue"], Value::Null);
    assert_eq!(row["cancel"], Value::Null);
    assert_eq!(row["failed"], 0);
}

#[test]
fn only_a_ctl_client_with_a_session_asks_and_one_thing_at_a_time() {
    let core = Core::start(&PINENTRY);
    let mut ui = core.client(Role::Ui);
    assert_eq!(begin(&mut ui).unwrap_err().code, "denied");
    ask_passphrase(&mut ui, "Unlock");
    assert_eq!(reply(&mut ui), Err("denied".into()));

    let mut asker = begun(&core);
    let mut stranger = core.client(Role::Ctl);
    ask_passphrase(&mut stranger, "Unlock");
    assert_eq!(reply(&mut stranger), Err("bad_request".into()));
    ask(&mut asker, json!({"kind": "login"}));
    assert_eq!(reply(&mut asker), Err("bad_request".into()));
    asker
        .fire("pinentry.ask", json!({"kind": "passphrase"}))
        .unwrap();
    ask_passphrase(&mut asker, "Unlock");
    let row = asking(&core);
    assert_eq!(row["message"], "Unlock");
    let second = asker
        .call("pinentry.ask", json!({"kind": "passphrase"}))
        .unwrap();
    assert_eq!(second.unwrap_err().code, "bad_request");
    stranger.call("pinentry.done", json!({})).unwrap().unwrap();
    answer(&mut ui, &row, PASSPHRASE).unwrap();
    assert_eq!(reply(&mut asker), Ok(json!({"text": PASSPHRASE})));
}

#[test]
fn an_unusable_passphrase_is_refused_and_the_ask_stays() {
    let core = Core::start(&PINENTRY);
    let mut ui = core.client(Role::Ui);
    let mut asker = begun(&core);
    ask(&mut asker, json!({"kind": "passphrase", "prompt": "PIN:"}));
    let row = asking(&core);
    assert_eq!(row["purpose"], "pin");
    for unusable in ["", "two\nlines", "a\0b"] {
        let refused = answer(&mut ui, &row, unusable).unwrap_err();
        assert_eq!(refused.code, "bad_request", "{unusable:?}");
    }
    let refused = ui
        .call("prompt.answer", json!({"id": row["id"]}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
    assert_eq!(asking(&core)["id"], row["id"]);
    answer(&mut ui, &row, "123456").unwrap();
    assert_eq!(reply(&mut asker), Ok(json!({"text": "123456"})));

    ask(
        &mut asker,
        json!({"kind": "passphrase", "prompt": "Passphrase:", "new": true}),
    );
    let row = asking(&core);
    assert_eq!(row["purpose"], "new");
    assert_eq!(row["ask"], json!({"echo": false, "new": true}));
    answer(&mut ui, &row, "").unwrap();
    assert_eq!(reply(&mut asker), Ok(json!({"text": ""})));
}
