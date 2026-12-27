#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::io::Read;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use common::Core;
use common::eventually;
use common::snap;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::Value;
use serde_json::json;

const SIGNATURE: &str = "SIG";
const BATCH: &str = "[[BATCH]]";
const BATCH_ANSWERS_APART: &str = "\n\n\n";
const CONNECTIONS_AT_ONCE: usize = 4;
const ANSWER_TAKES: Duration = Duration::from_millis(30);
const SHOWS_WITHIN: Duration = Duration::from_secs(10);
const BUILT_IN_KEYBOARD: &str = r#"I: Bus=0011 Vendor=0001 Product=0001 Version=ab83
N: Name="AT Translated Set 2 keyboard"
P: Phys=isa0060/serio0/input0
H: Handlers=sysrq kbd leds event0
B: PROP=0
B: EV=120013
B: KEY=402000007 ff9f207ac14057ff ffbeffdfffefffff fffffffffffffffe

"#;
const TOUCHPAD: &str = r#"I: Bus=0018 Vendor=0001 Product=0002 Version=0100
N: Name="ACME Touchpad"
P: Phys=i2c-ACME
H: Handlers=event1 mouse0
B: PROP=5
B: EV=b
B: KEY=e520 10000 0 0 0 0
B: ABS=2e0800000000003

"#;
const DESK_KEYBOARD: &str = r#"I: Bus=0005 Vendor=1111 Product=0003 Version=0100
N: Name="Acme Desk"
P: Phys=aa:bb
U: Uniq=cc:dd
H: Handlers=sysrq kbd leds event2
B: PROP=0
B: EV=120013
B: KEY=402000007 ff9f207ac14057ff ffbeffdfffefffff fffffffffffffffe

"#;
const MOUSE: &str = r#"I: Bus=0003 Vendor=1111 Product=0004 Version=0111
N: Name="Acme Mouse"
P: Phys=usb-1/input0
H: Handlers=mouse1 event3
B: PROP=0
B: EV=17
B: KEY=1f0000 0 0 0 0
B: REL=903

"#;

fn scratch(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("mars-core-input-{}-{name}", process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[derive(Default)]
struct Hyprland {
    config_ran_again: AtomicBool,
    silent: AtomicBool,
    connected: AtomicUsize,
    most_connected: AtomicUsize,
    asked: Mutex<Vec<String>>,
    keyboards: Mutex<Value>,
}

fn event_socket(run: &Path) -> UnixListener {
    let dir = run.join("hypr").join(SIGNATURE);
    fs::create_dir_all(&dir).unwrap();
    UnixListener::bind(dir.join(".socket2.sock")).unwrap()
}

impl Hyprland {
    fn start(run: &Path) -> Arc<Hyprland> {
        let dir = run.join("hypr").join(SIGNATURE);
        fs::create_dir_all(&dir).unwrap();
        let listener = UnixListener::bind(dir.join(".socket.sock")).unwrap();
        let hyprland = Arc::new(Hyprland::default());
        let serving = Arc::clone(&hyprland);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let serving = Arc::clone(&serving);
                thread::spawn(move || serving.serve(stream));
            }
        });
        hyprland
    }

    fn serve(&self, mut stream: UnixStream) {
        let connected = self.connected.fetch_add(1, Ordering::SeqCst) + 1;
        self.most_connected.fetch_max(connected, Ordering::SeqCst);
        let mut buffer = [0u8; 4096];
        let read = stream.read(&mut buffer).unwrap_or(0);
        let request = String::from_utf8_lossy(&buffer[..read]).to_string();
        thread::sleep(ANSWER_TAKES);
        self.connected.fetch_sub(1, Ordering::SeqCst);
        stream.write_all(self.answer(&request).as_bytes()).ok();
    }

    fn was_asked(&self, request: &str) -> bool {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .any(|asked| asked == request)
    }

    fn answer(&self, request: &str) -> String {
        self.asked.lock().unwrap().push(request.to_string());
        if request.starts_with("switchxkblayout ") {
            return "ok".to_string();
        }
        if request.starts_with("eval ") {
            if request.contains("input-feel.lua") {
                self.config_ran_again.store(true, Ordering::SeqCst);
            }
            return "ok".to_string();
        }
        let Some(batch) = request.strip_prefix(BATCH) else {
            return self.answer_one(request);
        };
        if self.silent.load(Ordering::SeqCst) {
            return String::new();
        }
        let answers: Vec<String> = batch.split(';').map(|ask| self.answer_one(ask)).collect();
        answers.join(BATCH_ANSWERS_APART)
    }

    fn answer_one(&self, question: &str) -> String {
        match question {
            "j/devices" => json!({"keyboards": *self.keyboards.lock().unwrap()}),
            "j/getoption input:sensitivity" => json!({"float": 0.3}),
            "j/getoption input:touchpad:natural_scroll" => {
                json!({"bool": self.config_ran_again.load(Ordering::SeqCst)})
            }
            _ => json!({}),
        }
        .to_string()
    }
}

fn attach(run: &Path, devices: &[&str]) {
    let root = run.join("root");
    fs::create_dir_all(root.join("proc/bus/input")).unwrap();
    fs::create_dir_all(root.join("dev/input")).unwrap();
    fs::write(root.join("proc/bus/input/devices"), devices.concat()).unwrap();
    let event = root
        .join("dev/input")
        .join(format!("event{}", devices.len()));
    fs::write(event, "").unwrap();
}

fn stored(run: &Path) -> String {
    fs::read_to_string(run.join("config/mars/settings.toml")).unwrap_or_default()
}

fn core_with(run: &Path, modules: &str) -> Core {
    let config = run.join("config").display().to_string();
    let root = run.join("root").display().to_string();
    Core::start_with(
        &["--modules", modules],
        &[
            ("XDG_RUNTIME_DIR", run.to_str().unwrap()),
            ("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE),
            ("XDG_CONFIG_HOME", config.as_str()),
            ("MARS_SYSROOT", root.as_str()),
        ],
    )
}

fn turn_natural_scrolling_on(page: &mut Client) {
    page.call("input.set", json!({"natural_scroll_touchpad": true}))
        .unwrap()
        .unwrap();
}

#[test]
fn a_change_shows_and_the_touchpad_stays() {
    let run = scratch("change");
    attach(&run, &[TOUCHPAD]);
    let _hyprland = Hyprland::start(&run);
    let core = core_with(&run, "input");
    let mut page = core.client(Role::Ctl);
    page.sub(&["input"]).unwrap().unwrap();
    let before = snap(&core.socket(), "input");
    assert_eq!(before["has_touchpad"], json!(true));
    assert_eq!(before["natural_scroll_touchpad"], json!(false));
    turn_natural_scrolling_on(&mut page);
    let after = snap(&core.socket(), "input");
    assert_eq!(after["has_touchpad"], json!(true));
    assert_eq!(after["natural_scroll_touchpad"], json!(true));
}

#[test]
fn the_last_state_stays_when_hyprland_stops_answering() {
    let run = scratch("silent");
    attach(&run, &[TOUCHPAD]);
    let hyprland = Hyprland::start(&run);
    let core = core_with(&run, "input");
    let mut page = core.client(Role::Ctl);
    page.sub(&["input"]).unwrap().unwrap();
    let before = snap(&core.socket(), "input");
    assert_eq!(before["has_touchpad"], json!(true));
    hyprland.silent.store(true, Ordering::SeqCst);
    turn_natural_scrolling_on(&mut page);
    assert_eq!(snap(&core.socket(), "input"), before);
}

#[test]
fn a_touchpad_nobody_could_ask_about_is_unknown() {
    let run = scratch("absent");
    let core = core_with(&run, "input");
    assert_eq!(snap(&core.socket(), "input")["has_touchpad"], json!(null));
}

#[test]
fn a_config_reload_stays_within_the_connection_limit() {
    let run = scratch("reload");
    let events = event_socket(&run);
    let hyprland = Hyprland::start(&run);
    let core = core_with(&run, "hypr,input,windows");
    let (mut events, _) = events.accept().unwrap();
    let mut page = core.client(Role::Ctl);
    page.sub(&["input", "windows"]).unwrap().unwrap();
    let before = snap(&core.socket(), "input");
    assert_eq!(before["natural_scroll_touchpad"], json!(false));
    hyprland.config_ran_again.store(true, Ordering::SeqCst);
    events.write_all(b"configreloaded>>\n").unwrap();
    eventually(SHOWS_WITHIN, || {
        snap(&core.socket(), "input")["natural_scroll_touchpad"] == json!(true)
    });
    let most = hyprland.most_connected.load(Ordering::SeqCst);
    assert!(most <= CONNECTIONS_AT_ONCE, "{most} at once");
}

fn followed(core: &Core) -> Client {
    let mut page = core.client(Role::Ctl);
    page.sub(&["input"]).unwrap().unwrap();
    page
}

#[test]
fn a_mouse_plugged_in_shows_and_a_touchpad_plugged_in_gets_its_speed() {
    let run = scratch("hotplug");
    attach(&run, &[BUILT_IN_KEYBOARD]);
    let hyprland = Hyprland::start(&run);
    let core = core_with(&run, "input");
    let _page = followed(&core);
    let before = snap(&core.socket(), "input");
    assert_eq!(before["has_mouse"], json!(false));
    assert_eq!(before["has_touchpad"], json!(false));
    attach(&run, &[BUILT_IN_KEYBOARD, MOUSE]);
    eventually(SHOWS_WITHIN, || {
        snap(&core.socket(), "input")["has_mouse"] == json!(true)
    });
    let feel = "eval mars_run_again([[touchpad-feel.lua]])";
    assert!(!hyprland.was_asked(feel));
    attach(&run, &[BUILT_IN_KEYBOARD, MOUSE, TOUCHPAD]);
    eventually(SHOWS_WITHIN, || {
        snap(&core.socket(), "input")["has_touchpad"] == json!(true)
    });
    assert!(hyprland.was_asked(feel));
}

#[test]
fn a_mouse_speed_leaves_the_touchpad_the_speed_it_had() {
    let run = scratch("speeds");
    attach(&run, &[TOUCHPAD, MOUSE]);
    let _hyprland = Hyprland::start(&run);
    let core = core_with(&run, "input");
    let mut page = followed(&core);
    page.call("input.set", json!({"sensitivity": -0.5}))
        .unwrap()
        .unwrap();
    let kept = stored(&run);
    assert!(kept.contains("sensitivity = -0.5"), "{kept}");
    assert!(kept.contains("touchpad_sensitivity = 0.3"), "{kept}");
}

#[test]
fn alt_and_super_are_swapped_on_a_connected_keyboard_only() {
    let run = scratch("swap");
    attach(&run, &[BUILT_IN_KEYBOARD, DESK_KEYBOARD]);
    let _hyprland = Hyprland::start(&run);
    let core = core_with(&run, "input");
    let mut page = followed(&core);
    assert_eq!(
        snap(&core.socket(), "input")["keyboards"],
        json!([{"key": "acme-desk", "name": "Acme Desk", "built_in": false, "swapped": false}])
    );
    let swap = |keyboard: &str| json!({"swap_alt_super": {"keyboard": keyboard, "on": true}});
    page.call("input.set", swap("acme-desk")).unwrap().unwrap();
    assert!(stored(&run).contains(r#"swap_alt_super = "acme-desk""#));
    assert_eq!(
        snap(&core.socket(), "input")["keyboards"][0]["swapped"],
        json!(true)
    );
    let built_in = page.call("input.set", swap("at-translated-set-2-keyboard"));
    assert_eq!(built_in.unwrap().unwrap_err().code, "not_found");
}

#[test]
fn keys_that_show_themselves_are_kept_and_listened_for_only_while_followed() {
    let run = scratch("keys");
    attach(&run, &[BUILT_IN_KEYBOARD]);
    let events = event_socket(&run);
    let hyprland = Hyprland::start(&run);
    let core = core_with(&run, "hypr,input");
    let (mut events, _) = events.accept().unwrap();
    let watch = "eval mars_run_again([[key-watch.lua]])";
    assert!(!hyprland.was_asked(watch));
    let mut page = followed(&core);
    eventually(SHOWS_WITHIN, || hyprland.was_asked(watch));
    assert_eq!(snap(&core.socket(), "input")["number_pad"], json!(false));
    let keyboard = "at-translated-set-2-keyboard";
    writeln!(events, "custom>>mars-key number-pad {keyboard}").unwrap();
    writeln!(
        events,
        "custom>>mars-key copilot true 3 125,42,193 {keyboard}"
    )
    .unwrap();
    eventually(SHOWS_WITHIN, || {
        snap(&core.socket(), "input")["number_pad"] == json!(true)
    });
    assert!(stored(&run).contains("number_pad = true"));
    let record = core.dir.join("state/mars/copilot-key.json");
    eventually(SHOWS_WITHIN, || record.exists());
    let stop = "eval if mars_stop_watching_keys then mars_stop_watching_keys() end";
    hyprland.asked.lock().unwrap().clear();
    page.unsub(&["input"]).unwrap();
    eventually(SHOWS_WITHIN, || hyprland.was_asked(stop));
}

#[test]
fn a_copilot_key_nobody_recorded_is_asked_for_and_a_slow_press_is_answered() {
    let run = scratch("copilot");
    let events = event_socket(&run);
    let hyprland = Hyprland::start(&run);
    let core = core_with(&run, "hypr,input");
    let (mut events, _) = events.accept().unwrap();
    let mut page = followed(&core);
    let watch = |state: &str| snap(&core.socket(), "input")["copilot_watch"] == json!(state);
    eventually(SHOWS_WITHIN, || watch("listening"));
    writeln!(events, "custom>>mars-key copilot-slow acme-desk").unwrap();
    eventually(SHOWS_WITHIN, || watch("too_slow"));
    let record = core.dir.join("state/mars/copilot-key.json");
    assert!(!record.exists());
    let stop = "eval if mars_stop_watching_keys then mars_stop_watching_keys() end";
    hyprland.asked.lock().unwrap().clear();
    page.unsub(&["input"]).unwrap();
    eventually(SHOWS_WITHIN, || hyprland.was_asked(stop));
    page.sub(&["input"]).unwrap().unwrap();
    eventually(SHOWS_WITHIN, || watch("listening"));
}

#[test]
fn a_press_is_settings_own_only_while_its_page_asks_for_one() {
    let run = scratch("asks");
    let events = event_socket(&run);
    let hyprland = Hyprland::start(&run);
    let core = core_with(&run, "hypr,input");
    let (mut events, _) = events.accept().unwrap();
    let asks = |asks: bool| {
        let verb = "mars_settings_asks_for_copilot_key";
        hyprland.was_asked(&format!("eval if {verb} then {verb}({asks}) end"))
    };
    let mut page = followed(&core);
    let listening = || snap(&core.socket(), "input")["copilot_watch"] == json!("listening");
    eventually(SHOWS_WITHIN, listening);
    assert!(!asks(true));
    page.sub(&["input.copilot_press"]).unwrap().unwrap();
    eventually(SHOWS_WITHIN, || asks(true));
    hyprland.asked.lock().unwrap().clear();
    writeln!(events, "configreloaded>>").unwrap();
    eventually(SHOWS_WITHIN, || asks(true));
    page.unsub(&["input.copilot_press"]).unwrap();
    eventually(SHOWS_WITHIN, || asks(false));
}

#[test]
fn a_copilot_key_is_recorded_with_nobody_following_and_never_over_a_record() {
    let run = scratch("learned");
    attach(&run, &[BUILT_IN_KEYBOARD]);
    let events = event_socket(&run);
    let hyprland = Hyprland::start(&run);
    let core = core_with(&run, "hypr,input");
    let (mut events, _) = events.accept().unwrap();
    let record = core.dir.join("state/mars/copilot-key.json");
    writeln!(
        events,
        "custom>>mars-key copilot true 3 125,42,193 acme-desk"
    )
    .unwrap();
    eventually(SHOWS_WITHIN, || {
        hyprland.was_asked("eval mars_run_again([[copilot-key.lua]])")
    });
    let kept = fs::read_to_string(&record).unwrap();
    assert!(kept.contains("acme-desk"), "{kept}");
    writeln!(
        events,
        "custom>>mars-key copilot false 9 125,42,193 acme-other"
    )
    .unwrap();
    let built_in = "at-translated-set-2-keyboard";
    writeln!(events, "custom>>mars-key number-pad {built_in}").unwrap();
    let _page = followed(&core);
    eventually(SHOWS_WITHIN, || {
        snap(&core.socket(), "input")["number_pad"] == json!(true)
    });
    assert_eq!(fs::read_to_string(&record).unwrap(), kept);
}

#[test]
fn switching_the_layout_switches_every_keyboard() {
    let run = scratch("layouts");
    attach(&run, &[BUILT_IN_KEYBOARD, DESK_KEYBOARD]);
    let keyboard = |name: &str, index: u64| {
        json!({"address": name, "name": name, "layout": "us,de", "variant": ",", "options": "",
               "active_layout_index": index, "main": name == "acme-desk",
               "capsLock": false, "numLock": false})
    };
    let built_in = "at-translated-set-2-keyboard";
    let keyboards = |desk: u64| {
        json!([
            keyboard(built_in, 0),
            keyboard("power-button", 0),
            keyboard("acme-desk", desk)
        ])
    };
    let events = event_socket(&run);
    let hyprland = Hyprland::start(&run);
    *hyprland.keyboards.lock().unwrap() = keyboards(0);
    let _core = core_with(&run, "hypr,input");
    let (mut events, _) = events.accept().unwrap();
    eventually(SHOWS_WITHIN, || hyprland.was_asked("j/devices"));
    thread::sleep(ANSWER_TAKES * 4);
    *hyprland.keyboards.lock().unwrap() = keyboards(1);
    writeln!(events, "activelayout>>acme-desk,German").unwrap();
    eventually(SHOWS_WITHIN, || {
        hyprland.was_asked(&format!("switchxkblayout {built_in} 1"))
    });
    assert!(!hyprland.was_asked("switchxkblayout power-button 1"));
}

#[test]
fn a_layout_shows_its_letters() {
    let run = scratch("letters");
    let core = core_with(&run, "input");
    let mut page = core.client(Role::Ctl);
    let german = page
        .call("input.letters", json!({"layout": "de"}))
        .unwrap()
        .unwrap();
    assert_eq!(german["rows"][1][5], json!("Z"));
    let unknown = page.call("input.letters", json!({"layout": "nowhere"}));
    assert_eq!(unknown.unwrap().unwrap_err().code, "not_found");
}
