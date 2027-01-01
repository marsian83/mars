#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use common::Core;
use common::TempFolder;
use common::eventually;
use common::snap;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_ext::wire::{FromExtension, ToExtension};
use serde_json::{Value, json};

const WAIT: Duration = Duration::from_secs(10);

const MANIFEST: &str = r#"
name = "Probe"
wake = "while-on"
commands = ["ping"]

[topics]
status = "state"
items = "list"

[uses]
commands = ["test.get", "test.caller"]

[hooks]
"notify.incoming" = { apps = ["probe-app"] }

[[ui]]
name = "item"
file = "ProbeItem.qml"
layer = "bar"
run = "start"

[[ui]]
name = "panel"
file = "Probe.qml"
layer = "panel"
"#;

struct Folders {
    prefix: PathBuf,
    runtime: PathBuf,
    config: PathBuf,
    _root: TempFolder,
}

impl Folders {
    fn extension(&self) -> PathBuf {
        self.prefix.join("share/mars/extensions/probe")
    }
}

fn folders(name: &str) -> Folders {
    let root = TempFolder::new(&format!("ext-{name}"));
    let extension = root.join("prefix/share/mars/extensions/probe");
    fs::create_dir_all(&extension).unwrap();
    fs::write(extension.join("manifest.toml"), MANIFEST).unwrap();
    let runtime = root.join("run");
    fs::create_dir_all(runtime.join("mars-ext")).unwrap();
    Folders {
        prefix: root.join("prefix"),
        runtime,
        config: root.join("config"),
        _root: root,
    }
}

struct Extension {
    lines: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Extension {
    fn accepted(listener: &UnixListener) -> Extension {
        let (stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        Extension {
            writer: stream.try_clone().unwrap(),
            lines: BufReader::new(stream),
        }
    }

    fn heard(&mut self) -> ToExtension {
        let mut line = String::new();
        self.lines.read_line(&mut line).unwrap();
        ToExtension::decode(line.as_bytes()).unwrap_or_else(|| panic!("no message: {line:?}"))
    }

    fn say(&mut self, message: &FromExtension) {
        self.writer.write_all(&message.encode()).unwrap();
    }
}

fn started(folders: &Folders) -> (Core, UnixListener) {
    started_with(folders, "ext,test")
}

fn started_with(folders: &Folders, modules: &str) -> (Core, UnixListener) {
    let listener = UnixListener::bind(folders.runtime.join("mars-ext/probe.sock")).unwrap();
    let core = Core::start_with(
        &["--modules", modules],
        &[
            ("MARS_PREFIX", folders.prefix.to_str().unwrap()),
            ("XDG_RUNTIME_DIR", folders.runtime.to_str().unwrap()),
            ("XDG_CONFIG_HOME", folders.config.to_str().unwrap()),
        ],
    );
    (core, listener)
}

fn call(socket: &Path, verb: &str) -> Result<Value, String> {
    call_with(socket, verb, json!({}))
}

fn call_with(socket: &Path, verb: &str, args: Value) -> Result<Value, String> {
    let mut client = Client::connect(socket, Role::Ctl).unwrap();
    client.call(verb, args).unwrap().map_err(|error| error.code)
}

fn switch(core: &Core, id: &str, on: bool) -> Result<Value, String> {
    call_with(&core.socket(), "ext.switch", json!({"id": id, "on": on}))
}

fn settings(folders: &Folders) -> PathBuf {
    folders.config.join("mars/settings.toml")
}

fn is_on(core: &Core) -> Value {
    snap(&core.socket(), "ext")["installed"][0]["on"].clone()
}

#[test]
fn an_extension_publishes_its_own_topics_and_answers_its_own_commands() {
    let folders = folders("publish");
    let (core, listener) = started(&folders);
    let mut extension = Extension::accepted(&listener);
    assert_eq!(
        extension.heard(),
        ToExtension::Tell {
            body: json!({"shown": []})
        }
    );
    extension.say(&FromExtension::Publish {
        topic: "status".into(),
        value: json!({"working": 2}),
    });
    extension.say(&FromExtension::Publish {
        topic: "items".into(),
        value: json!([{"id": "a"}]),
    });
    assert_eq!(
        snap(&core.socket(), "ext.probe.status"),
        json!({"working": 2})
    );
    assert_eq!(
        snap(&core.socket(), "ext.probe.items"),
        json!([{"id": "a"}])
    );
    let socket = core.socket();
    let caller = thread::spawn(move || call(&socket, "ext.probe.ping"));
    let ToExtension::Call { id, op, .. } = extension.heard() else {
        panic!("a call for the extension");
    };
    assert_eq!(op, "ping");
    extension.say(&FromExtension::Done {
        id,
        body: json!({"pong": true}),
    });
    assert_eq!(caller.join().unwrap(), Ok(json!({"pong": true})));
}

#[test]
fn core_refuses_what_the_manifest_doesnt_name() {
    let folders = folders("refuse");
    let (core, listener) = started(&folders);
    let mut extension = Extension::accepted(&listener);
    extension.heard();
    assert_eq!(
        call(&core.socket(), "ext.probe.forget"),
        Err("unknown".into())
    );
    assert_eq!(
        call(&core.socket(), "ext.other.ping"),
        Err("unknown".into())
    );
    extension.say(&FromExtension::Call {
        id: 7,
        op: "test2.get".into(),
        args: json!({}),
    });
    let ToExtension::Failed { id, code, .. } = extension.heard() else {
        panic!("a refusal");
    };
    assert_eq!((id, code.as_str()), (7, "denied"));
    extension.say(&FromExtension::Call {
        id: 8,
        op: "test.get".into(),
        args: json!({}),
    });
    let ToExtension::Done { id, body } = extension.heard() else {
        panic!("test.get's answer");
    };
    assert_eq!(id, 8);
    assert!(body.get("seen").is_some(), "{body}");
    extension.say(&FromExtension::Publish {
        topic: "secret".into(),
        value: json!({"x": 1}),
    });
    extension.say(&FromExtension::Publish {
        topic: "status".into(),
        value: json!(["not", "a", "state"]),
    });
    extension.say(&FromExtension::Publish {
        topic: "status".into(),
        value: json!({"after": true}),
    });
    assert_eq!(
        snap(&core.socket(), "ext.probe.status"),
        json!({"after": true})
    );
}

#[test]
fn a_while_on_extension_is_connected_again_when_it_stops() {
    let folders = folders("again");
    let (core, listener) = started(&folders);
    let mut extension = Extension::accepted(&listener);
    extension.heard();
    drop(extension);
    let mut again = Extension::accepted(&listener);
    again.heard();
    again.say(&FromExtension::Publish {
        topic: "status".into(),
        value: json!({"second": true}),
    });
    eventually(WAIT, || {
        snap(&core.socket(), "ext.probe.status") == json!({"second": true})
    });
}

#[test]
fn an_extensions_bar_item_and_panel_are_published_and_its_item_joins_the_bar() {
    let folders = folders("bar");
    let (core, _listener) = started_with(&folders, "ext,bar,test");
    let installed = snap(&core.socket(), "ext");
    let extension = folders.extension();
    assert_eq!(
        installed,
        json!({"installed": [{
            "id": "probe",
            "surface": "ext.probe",
            "name": "Probe",
            "summary": "",
            "line": "",
            "devices": "",
            "on": true,
            "unit": "mars-ext@probe.service",
            "slice": "app-mars\\x2dextensions-probe.slice",
            "package": "mars-ext-probe",
            "parts": [
                {"name": "item", "surface": "ext.probe", "file": extension.join("ProbeItem.qml"), "layer": "bar"},
                {"name": "panel", "surface": "ext.probe.panel", "file": extension.join("Probe.qml"), "layer": "panel"},
            ],
            "uses": {
                "topics": [],
                "commands": ["test.caller", "test.get"],
                "hooks": [{"point": "notify.incoming", "apps": ["probe-app"]}],
            },
        }]})
    );
    let bar = snap(&core.socket(), "bar");
    assert_eq!(
        bar["items"]["start"],
        json!(["calendar", "media", "ext.probe"])
    );
    assert_eq!(bar["moved"], json!(false));
}

#[test]
fn an_extension_hears_only_its_own_surfaces_shown() {
    let folders = folders("shown");
    let (core, listener) = started(&folders);
    let mut extension = Extension::accepted(&listener);
    extension.heard();
    let mut ui = Client::connect(&core.socket(), Role::Ui).unwrap();
    ui.call(
        "ui.shown",
        json!({"surfaces": ["bar", "probe", "ext.probe", "ext.probe.detail", "ext.probes"]}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        extension.heard(),
        ToExtension::Tell {
            body: json!({"shown": ["ext.probe", "ext.probe.detail"]})
        }
    );
}

#[test]
fn a_core_call_with_args_that_arent_an_object_is_refused() {
    let folders = folders("args");
    let (_core, listener) = started(&folders);
    let mut extension = Extension::accepted(&listener);
    extension.heard();
    extension.say(&FromExtension::Call {
        id: 3,
        op: "test.get".into(),
        args: Value::Null,
    });
    let ToExtension::Failed { id, code, .. } = extension.heard() else {
        panic!("a refusal");
    };
    assert_eq!((id, code.as_str()), (3, "bad_request"));
}

#[test]
fn an_extensions_core_call_comes_from_a_ctl_client_of_its_own() {
    let folders = folders("caller");
    let (_core, listener) = started(&folders);
    let mut extension = Extension::accepted(&listener);
    extension.heard();
    extension.say(&FromExtension::Call {
        id: 4,
        op: "test.caller".into(),
        args: json!({}),
    });
    let ToExtension::Done { id, body } = extension.heard() else {
        panic!("test.caller's answer");
    };
    assert_eq!(
        (id, body),
        (4, json!({"role": "ctl", "core_itself": false}))
    );
}

#[test]
fn a_hook_reaches_the_running_extension_for_the_apps_it_named_and_its_answer_counts() {
    let folders = folders("hook");
    let (core, listener) = started(&folders);
    let mut extension = Extension::accepted(&listener);
    extension.heard();
    let socket = core.socket();
    let asking = thread::spawn(move || {
        let mut client = Client::connect(&socket, Role::Ctl).unwrap();
        client
            .call("test.hook", json!({"app": "probe-app"}))
            .unwrap()
    });
    let ToExtension::Hook { id, hook, event } = extension.heard() else {
        panic!("a hook for the extension");
    };
    assert_eq!(
        (hook.as_str(), &event),
        (
            "notify.incoming",
            &json!({"app": "probe-app", "app_id": ""})
        )
    );
    extension.say(&FromExtension::Done {
        id,
        body: json!("cancel"),
    });
    assert_eq!(asking.join().unwrap(), Ok(json!({"answer": "cancel"})));
    let mut client = Client::connect(&core.socket(), Role::Ctl).unwrap();
    assert_eq!(
        client
            .call("test.hook", json!({"app": "other-app"}))
            .unwrap(),
        Ok(json!({"answer": "pass"}))
    );
    let socket = core.socket();
    thread::spawn(move || call(&socket, "ext.probe.ping"));
    assert!(matches!(extension.heard(), ToExtension::Call { op, .. } if op == "ping"));
}

#[test]
fn a_followed_core_topic_is_sent_at_the_start_and_again_when_it_changes() {
    let folders = folders("follow");
    let following = MANIFEST.replace(
        "commands = [\"test.get\", \"test.caller\"]",
        "commands = [\"test.get\", \"test.caller\"]\ntopics = [\"test.state\"]",
    );
    fs::write(folders.extension().join("manifest.toml"), following).unwrap();
    let (core, listener) = started(&folders);
    let mut extension = Extension::accepted(&listener);
    extension.heard();
    assert!(matches!(
        extension.heard(),
        ToExtension::Topic { topic, .. } if topic == "test.state"
    ));
    let mut client = Client::connect(&core.socket(), Role::Ctl).unwrap();
    client
        .call("test.state", json!({"value": {"n": 1}}))
        .unwrap()
        .unwrap();
    assert_eq!(
        extension.heard(),
        ToExtension::Topic {
            topic: "test.state".into(),
            value: json!({"n": 1}),
        }
    );
}

#[test]
fn switching_an_extension_off_and_on_again_writes_the_off_list_and_connects_again() {
    let folders = folders("switch");
    let (core, listener) = started(&folders);
    let mut extension = Extension::accepted(&listener);
    extension.heard();
    assert_eq!(switch(&core, "probe", false), Ok(json!({"on": false})));
    assert_eq!(is_on(&core), json!(false));
    let written = fs::read_to_string(settings(&folders)).unwrap();
    assert!(
        written.contains("[extensions]") && written.contains("probe"),
        "{written}"
    );
    let mut line = String::new();
    assert_eq!(extension.lines.read_line(&mut line).unwrap(), 0, "{line}");
    assert_eq!(
        call(&core.socket(), "ext.probe.ping"),
        Err("unavailable".into())
    );
    assert_eq!(switch(&core, "nobody", false), Err("bad_request".into()));
    assert_eq!(switch(&core, "probe", true), Ok(json!({"on": true})));
    assert_eq!(is_on(&core), json!(true));
    let mut again = Extension::accepted(&listener);
    again.heard();
    let written = fs::read_to_string(settings(&folders)).unwrap();
    assert!(!written.contains("probe"), "{written}");
}

#[test]
fn an_extension_off_at_start_is_never_connected() {
    let folders = folders("off");
    fs::create_dir_all(folders.config.join("mars")).unwrap();
    fs::write(settings(&folders), "[extensions]\noff = [\"probe\"]\n").unwrap();
    let (core, listener) = started(&folders);
    assert_eq!(is_on(&core), json!(false));
    assert_eq!(
        call(&core.socket(), "ext.probe.ping"),
        Err("unavailable".into())
    );
    listener.set_nonblocking(true).unwrap();
    thread::sleep(Duration::from_millis(500));
    assert_eq!(
        listener.accept().map(drop).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
}

#[test]
fn activity_lists_each_extension_as_a_feature_and_hands_its_switch_to_ext() {
    let folders = folders("activity");
    let (core, listener) = started_with(&folders, "ext,activity,test");
    let mut extension = Extension::accepted(&listener);
    extension.heard();
    assert_eq!(
        call_with(
            &core.socket(),
            "activity.feature",
            json!({"id": "ext.probe", "on": false})
        ),
        Ok(json!({"off": ["ext.probe"], "on": []}))
    );
    assert_eq!(is_on(&core), json!(false));
    let feature = |activity: &Value| {
        activity["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|group| group["rows"].as_array().into_iter().flatten())
            .find(|row| row["id"] == "ext.probe")
            .cloned()
    };
    let mut row = None;
    eventually(WAIT, || {
        row = feature(&snap(&core.socket(), "activity"));
        row.is_some()
    });
    let row = row.unwrap();
    assert_eq!(
        (&row["name"], &row["glyph"], &row["state"]),
        (&json!("Probe"), &json!("extensions"), &json!("off"))
    );
}
