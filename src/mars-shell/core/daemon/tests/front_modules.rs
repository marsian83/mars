#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use common::{Core, SHORT_WAIT, eventually, snap, until};
use mars_core_proto::client::Client;
use mars_core_proto::{FromCore, Role};
use serde_json::json;

const FINISHED_SHEET_HIDES_WITHIN: Duration = Duration::from_secs(2);

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mars-core-front-{}-{name}", std::process::id()));
    common::remove_dir_if_present(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn door(core: &Core) -> impl Fn(&[&str]) + '_ {
    let sock = UnixDatagram::unbound().unwrap();
    move |words: &[&str]| {
        sock.send_to(words.join("\0").as_bytes(), core.front())
            .unwrap();
    }
}

#[test]
fn recording_follows_the_pidfile_and_counts() {
    let dir = scratch("record");
    let bin = scratch("record-bin");
    let core = Core::start_with(
        &["--modules", "record"],
        &[
            ("XDG_RUNTIME_DIR", dir.to_str().unwrap()),
            ("PATH", bin.to_str().unwrap()),
        ],
    );
    let send = door(&core);
    assert_eq!(snap(&core.socket(), "record")["on"], false);
    let start = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        - 65.0;
    std::fs::write(
        dir.join("wf-recorder.pid"),
        format!("{}\n", std::process::id()),
    )
    .unwrap();
    std::fs::write(dir.join("wf-recorder.start"), format!("{start}\n")).unwrap();
    send(&["send", "bar", "recording"]);
    eventually(SHORT_WAIT, || snap(&core.socket(), "record")["on"] == true);
    let seconds = snap(&core.socket(), "record")["seconds"].as_i64().unwrap();
    assert!((60..70).contains(&seconds), "{seconds}");
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    gone.wait().unwrap();
    std::fs::write(dir.join("wf-recorder.pid"), format!("{}\n", gone.id())).unwrap();
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "record")["on"] == false
    });
    common::remove_dir_if_present(&dir);
    common::remove_dir_if_present(&bin);
}

#[test]
fn mars_capture_tools_are_only_what_core_runs_itself() {
    let bin = scratch("capture-bin");
    let core = Core::start_with(
        &["--modules", "capture"],
        &[("PATH", bin.to_str().unwrap())],
    );
    let mut c = core.client(Role::Ctl);
    let e = c.call("capture.record", json!({})).unwrap().unwrap_err();
    assert_eq!(e.code, "unavailable", "{e:?}");
    let e = c
        .call("capture.screenshot", json!({"area": "everything"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(e.code, "bad_request", "{e:?}");
    let e = c
        .call(
            "capture.shot",
            json!({"output": "eDP-1", "path": "/tmp/x.ppm"}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(e.code, "denied", "{e:?}");
    common::remove_dir_if_present(&bin);
}

#[test]
fn setup_sheet_through_a_run() {
    let core = Core::start(&["--modules", "setup"]);
    let send = door(&core);
    let epoch = "1794600000";
    send(&[
        "send", "setup", "step", epoch, "Checking", "what", "changed",
    ]);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "setup")["state"] == "running"
    });
    let s = snap(&core.socket(), "setup");
    assert_eq!(
        (s["text"].as_str(), s["sheet"].as_bool()),
        (Some("Checking what changed"), Some(true))
    );
    send(&["send", "setup", "pause", epoch]);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "setup")["state"] == "paused"
    });
    assert_eq!(
        snap(&core.socket(), "setup")["sheet"],
        false,
        "the password prompt gets the screen"
    );
    send(&["send", "setup", "step", epoch, "Linking"]);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "setup")["text"] == "Linking"
    });
    let mut ui = core.client(Role::Ui);
    ui.call("setup.dismiss", json!({})).unwrap().unwrap();
    let s = snap(&core.socket(), "setup");
    assert_eq!(
        (s["dismissed"].as_bool(), s["sheet"].as_bool()),
        (Some(true), Some(false))
    );
    send(&["open", "setup"]);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "setup")["dismissed"] == false
    });
    send(&["send", "setup", "done", epoch]);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "setup")["state"] == "done"
    });
    assert_eq!(snap(&core.socket(), "setup")["title"], "All set");
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "setup")["sheet"] == false
    });
    send(&["send", "setup", "step", "1794600100", "Again"]);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "setup")["title"] == "Refreshing your setup"
    });
}

#[test]
fn a_run_that_starts_right_after_another_keeps_its_sheet() {
    let core = Core::start(&["--modules", "setup"]);
    let send = door(&core);
    send(&["send", "setup", "step", "1794600000", "Linking"]);
    send(&["send", "setup", "done", "1794600000"]);
    send(&["send", "setup", "step", "1794600100", "Again"]);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "setup")["text"] == "Again"
    });
    thread::sleep(FINISHED_SHEET_HIDES_WITHIN);
    let setup = snap(&core.socket(), "setup");
    assert_eq!(setup["state"], "running");
    assert_eq!(setup["sheet"], true);
}

fn pill(core: &Core) -> serde_json::Value {
    snap(&core.socket(), "dictate.pill")
}

#[test]
fn dictation_pill_and_its_undo() {
    let data = scratch("dictate");
    std::fs::create_dir_all(data.join("mars-dictate")).unwrap();
    std::fs::write(
        data.join("mars-dictate/words.tsv"),
        "# mine\njudy\tJudy\nbob\tBob\n",
    )
    .unwrap();
    let core = Core::start_with(
        &["--modules", "dictate"],
        &[("XDG_DATA_HOME", data.to_str().unwrap())],
    );
    let send = door(&core);
    send(&["send", "dictate", "state", "listening"]);
    for _ in 0..6 {
        send(&["send", "dictate", "level", "0.0003"]);
    }
    send(&["send", "dictate", "level", "0.05"]);
    send(&["send", "dictate", "live", "hello world"]);
    eventually(SHORT_WAIT, || pill(&core)["live"] == "hello world");
    assert_eq!(pill(&core)["mode"], "listening");
    let level = snap(&core.socket(), "dictate.level");
    assert!(
        level.as_f64().unwrap() > 0.5,
        "a voice well over the room: {level}"
    );
    send(&["send", "dictate", "done"]);
    eventually(SHORT_WAIT, || pill(&core)["mode"] == "done");
    eventually(SHORT_WAIT, || pill(&core)["mode"].is_null());
    send(&["send", "dictate", "learned", "judy", "Judy"]);
    eventually(SHORT_WAIT, || {
        pill(&core)["learned"] == json!({"heard": "judy", "meant": "Judy"})
    });
    let mut ui = core.client(Role::Ui);
    let r = ui
        .call(
            "dictate.undo_learned",
            json!({"heard": "judy", "meant": "Judy"}),
        )
        .unwrap()
        .unwrap();
    assert_eq!(r, json!({"forgotten": true}));
    assert_eq!(
        std::fs::read_to_string(data.join("mars-dictate/words.tsv")).unwrap(),
        "# mine\nbob\tBob\n"
    );
    assert_eq!(pill(&core)["message"]["text"], "Forgot “Judy”");
    let e = ui
        .call(
            "dictate.undo_learned",
            json!({"heard": "judy", "meant": "Judy"}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(e.code, "not_found", "taken once");
    common::remove_dir_if_present(&data);
}

fn welcome_core() -> Core {
    Core::start(&["--modules", "welcome"])
}

fn connected_ui(core: &Core) -> Client {
    let mut ui = core.client(Role::Ui);
    ui.sub(&["ui"]).unwrap().unwrap();
    ui
}

fn the_panel_is_told(ui: &mut Client, verb: &str) {
    until(
        ui,
        SHORT_WAIT,
        |m| matches!(m, FromCore::Ev { ev, data, .. } if ev == verb && data["panel"] == "welcome"),
    );
}

fn welcome_shows(ui: &mut Client, shows: bool) {
    let surfaces: &[&str] = if shows { &["welcome"] } else { &[] };
    ui.call("ui.shown", json!({ "surfaces": surfaces }))
        .unwrap()
        .unwrap();
}

#[test]
fn the_front_door_opens_and_closes_the_welcome() {
    let core = welcome_core();
    let send = door(&core);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "welcome")["stage"] == "finished"
    });
    let mut ui = connected_ui(&core);
    send(&["open", "welcome"]);
    the_panel_is_told(&mut ui, "ui.open");
    welcome_shows(&mut ui, true);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "welcome")["open"] == true
    });
    send(&["close", "welcome"]);
    the_panel_is_told(&mut ui, "ui.close");
    welcome_shows(&mut ui, false);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "welcome")["open"] == false
    });
    assert_eq!(snap(&core.socket(), "welcome")["stage"], "finished");
}

#[test]
fn a_first_login_opens_the_welcome_once_and_closing_it_with_nothing_left_finishes_it() {
    let mut core = welcome_core();
    let state = core.dir.join("state/mars");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("welcome.json"), r#"{"stage":"first"}"#).unwrap();
    core.restart();
    let mut ui = connected_ui(&core);
    the_panel_is_told(&mut ui, "ui.open");
    welcome_shows(&mut ui, true);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "welcome")["open"] == true
    });
    core.restart();
    let mut ui = connected_ui(&core);
    welcome_shows(&mut ui, true);
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "welcome")["open"] == true
    });
    ui.call("welcome.close", json!({})).unwrap().unwrap();
    let mut opened_again = false;
    until(&mut ui, SHORT_WAIT, |m| match m {
        FromCore::Ev { ev, .. } if ev == "ui.open" => {
            opened_again = true;
            false
        }
        FromCore::Ev { ev, .. } => ev == "ui.close",
        _ => false,
    });
    assert!(
        !opened_again,
        "a core restart in the same login doesn't greet again"
    );
    assert_eq!(snap(&core.socket(), "welcome")["stage"], "finished");
    let saved = std::fs::read_to_string(state.join("welcome.json")).unwrap();
    assert!(saved.contains(r#""stage":"finished""#), "{saved}");
}
