#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::symlink;
use std::os::unix::net::{UnixDatagram, UnixListener};
use std::path::{Path, PathBuf};
use std::process;
use std::thread;
use std::time::Duration;

use common::{Core, GIVES_UP_AFTER, SHORT_WAIT, eventually, next, snap};
use mars_core_proto::client::Client;
use mars_core_proto::{FromCore, Role};
use serde_json::{Value, json};

fn scratch(name: &str) -> PathBuf {
    let d = env::temp_dir().join(format!("mars-core-display-{}-{name}", process::id()));
    fs::remove_dir_all(&d).unwrap_or_default();
    fs::create_dir_all(&d).unwrap();
    d
}

fn write(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn homes(run: &Path) -> [(&'static str, String); 2] {
    [
        ("XDG_STATE_HOME", format!("{}-state", run.display())),
        ("XDG_CONFIG_HOME", format!("{}-config", run.display())),
    ]
}

fn start_display(args: &[&str], run: &Path, env: &[(&str, &str)]) -> Core {
    remove_homes(run);
    let homes = homes(run);
    let mut all = vec![("XDG_RUNTIME_DIR", run.to_str().unwrap())];
    all.extend(homes.iter().map(|(name, dir)| (*name, dir.as_str())));
    all.extend_from_slice(env);
    Core::start_with(args, &all)
}

fn remove_homes(run: &Path) {
    for (_, dir) in homes(run) {
        fs::remove_dir_all(dir).unwrap_or_default();
    }
}

fn tree_text(root: &Path) -> Vec<(PathBuf, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                let text = fs::read_to_string(&p).unwrap_or_default();
                out.push((p, text));
            }
        }
    }
    out.sort();
    out
}

fn backlight(root: &Path) -> PathBuf {
    root.join("sys/class/backlight/intel_backlight")
}

fn make_tree(root: &Path) {
    let bl = backlight(root);
    write(&bl.join("brightness"), "12\n");
    write(&bl.join("max_brightness"), "400\n");
    write(&bl.join("actual_brightness"), "12\n");
    let second = root.join("sys/class/backlight/zz_other");
    write(&second.join("brightness"), "1\n");
    write(&second.join("max_brightness"), "1\n");
    let led = root.join("sys/class/leds/samsung-galaxybook::kbd_backlight");
    write(&led.join("brightness"), "2\n");
    write(&led.join("max_brightness"), "3\n");
}

const NOT_RUNNING: &str = r#"{"running": false, "on": false, "held": false, "until_words": "",
    "stated": "", "place_known": false, "schedule": "custom", "from": "21:00", "to": "07:00",
    "warmth": 3400, "warmth_min": 2700, "warmth_max": 5000}"#;

fn assert_display_followed(core: &Core, root: &Path, run: &Path) {
    let d = snap(&core.socket(), "display");
    let not_running: Value = serde_json::from_str(NOT_RUNNING).unwrap();
    assert_eq!(
        d,
        json!({"backlight": {"device": "intel_backlight", "value": 12, "max": 400, "level": 0.03, "percent": 3},
               "kbd": {"level": 2, "max": 3}, "nightlight": not_running})
    );
    write(&backlight(root).join("brightness"), "200\n");
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "display")["backlight"]["percent"] == 50
    });
    let state = run.join("mars-nightlight.state");
    write(
        &state,
        "on=1 until=1765071000 until_is=time held=1 sunset=0 sunrise=0 place=0\n",
    );
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "display")["nightlight"]["on"] == true
    });
    let shown = snap(&core.socket(), "display")["nightlight"].clone();
    assert_eq!(
        (
            &shown["running"],
            &shown["held"],
            &shown["until"],
            &shown["until_is"]
        ),
        (
            &json!(true),
            &json!(true),
            &json!(1_765_071_000_i64),
            &json!("time")
        )
    );
    assert!(
        shown["until_words"].as_str().unwrap().starts_with("until "),
        "{shown}"
    );
    assert!(
        shown["stated"].as_str().unwrap().starts_with("On until "),
        "{shown}"
    );
    fs::remove_file(state).unwrap();
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "display")["nightlight"] == not_running
    });
}

fn next_osd(ui: &mut Client) -> (String, Value) {
    match next(ui, SHORT_WAIT) {
        FromCore::Ev { ev, data, .. } => (ev.into_owned(), data.into_owned()),
        other => panic!("{other:?}"),
    }
}

fn assert_osd_pops_up(core: &Core, ui: &mut Client) {
    let door = UnixDatagram::unbound().unwrap();
    let send = |words: &[&str]| {
        door.send_to(words.join("\0").as_bytes(), core.front())
            .unwrap();
    };
    send(&["send", "osd", "volume", "up"]);
    send(&["send", "osd", "brightness", "down"]);
    send(&["send", "osd", "level", "x"]);
    send(&[
        "send",
        "osd",
        "show",
        "night-light-symbolic",
        "Night",
        "light",
        "on",
    ]);
    let (ev, data) = next_osd(ui);
    assert_eq!(ev, "osd.show");
    assert_eq!(
        data,
        json!({"kind": "message", "icon": "night-light-symbolic", "text": "Night light on"})
    );
    send(&[
        "send",
        "osd",
        "level",
        "keyboard-brightness-symbolic",
        "2",
        "3",
    ]);
    let (_, data) = next_osd(ui);
    assert_eq!(data["steps"], 3);
    assert_eq!(data["value"], json!(2.0 / 3.0));
    ui.call("osd.level", json!({"icon": "k", "n": 1, "max": 20}))
        .unwrap()
        .unwrap();
    let (_, data) = next_osd(ui);
    assert_eq!(
        (data["steps"].clone(), data["value"].clone()),
        (json!(0), json!(0.05))
    );
}

#[test]
fn backlights_and_night_light_followed_osd_pops_up() {
    let root = scratch("sys");
    let run = scratch("run");
    make_tree(&root);
    let before = tree_text(&root);
    let core = start_display(
        &["--modules", "display,osd", "--observe"],
        &run,
        &[("MARS_SYSROOT", root.to_str().unwrap())],
    );
    assert_display_followed(&core, &root, &run);
    let mut ui = core.client(Role::Ui);
    ui.sub(&["osd"]).unwrap().unwrap();
    assert_osd_pops_up(&core, &mut ui);
    for (verb, args) in [
        ("osd.volume", json!({"step": "up"})),
        ("osd.brightness", json!({"step": "down"})),
        ("osd.mic", json!({})),
        ("osd.player", json!({"cmd": "next"})),
        ("display.brightness", json!({"step": "up"})),
        ("display.nightlight", json!({"on": true})),
    ] {
        assert_eq!(
            ui.call(verb, args).unwrap().unwrap_err().code,
            "denied",
            "{verb}"
        );
    }
    let mut want = before;
    for (p, t) in &mut want {
        if p.ends_with("intel_backlight/brightness") {
            *t = "200\n".into();
        }
    }
    assert_eq!(tree_text(&root), want);
    drop(core);
    fs::remove_dir_all(&root).unwrap();
    remove_homes(&run);
    fs::remove_dir_all(&run).unwrap();
}

fn brightness_from_the_panel_and_the_keys(root: &Path, ui: &mut Client, bin: &Path) {
    ui.call("display.brightness", json!({"set": 0.5}))
        .unwrap()
        .unwrap();
    assert_eq!(
        common::calls(bin),
        ["brightnessctl -q -d intel_backlight set 200"]
    );
    ui.call("display.brightness", json!({"set": 0.0}))
        .unwrap()
        .unwrap();
    assert_eq!(
        common::calls(bin)[1],
        "brightnessctl -q -d intel_backlight set 4"
    );
    write(&backlight(root).join("brightness"), "12\n");
    ui.call("osd.brightness", json!({"step": "up"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        common::calls(bin)[2],
        "brightnessctl -q -d intel_backlight --min-value=4 set +5%"
    );
    let (_, popup) = next_osd(ui);
    assert_eq!(
        popup,
        json!({"kind": "level", "icon": "sun", "value": 0.25, "before": 0.03, "muted": false,
               "push": 0, "number": true, "control": "brightness"})
    );
}

fn night_light_switches_through_its_socket(ui: &mut Client, run: &Path) {
    assert_eq!(
        ui.call("display.nightlight", json!({"on": true}))
            .unwrap()
            .unwrap_err()
            .code,
        "unavailable",
        "no daemon, no switch"
    );
    let listener = UnixListener::bind(run.join("mars-nightlight.sock")).unwrap();
    let heard = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        (&stream).write_all(b"on\n").unwrap();
        line
    });
    ui.call("display.nightlight", json!({"on": true}))
        .unwrap()
        .unwrap();
    assert_eq!(heard.join().unwrap(), "on\n");
}

#[test]
fn brightness_and_night_light_act_through_their_program_and_socket() {
    let root = scratch("sys-act");
    let run = scratch("run-act");
    let bin = scratch("bin-act");
    make_tree(&root);
    common::logging_script(
        &bin,
        "brightnessctl",
        &format!(
            "echo 100 > {}\n",
            backlight(&root).join("brightness").display()
        ),
    );
    let core = start_display(
        &["--modules", "display,osd"],
        &run,
        &[
            ("MARS_SYSROOT", root.to_str().unwrap()),
            ("PATH", bin.to_str().unwrap()),
        ],
    );
    let mut ui = core.client(Role::Ui);
    ui.sub(&["osd"]).unwrap().unwrap();
    brightness_from_the_panel_and_the_keys(&root, &mut ui, &bin);
    night_light_switches_through_its_socket(&mut ui, &run);
    drop(core);
    remove_homes(&run);
    for dir in [root, run, bin] {
        fs::remove_dir_all(dir).unwrap();
    }
}

fn make_two_gpu_tree(root: &Path) {
    let connector = root.join("sys/devices/0000:04:00.0/drm/card1/card1-eDP-1");
    write(&connector.join("status"), "connected\n");
    fs::create_dir_all(root.join("sys/class/drm")).unwrap();
    symlink(&connector, root.join("sys/class/drm/card1-eDP-1")).unwrap();
    for (name, level, top) in [
        ("amdgpu_bl0", "0\n", "255\n"),
        ("amdgpu_bl1", "48000\n", "96000\n"),
    ] {
        let light = root.join("sys/class/backlight").join(name);
        write(&light.join("brightness"), level);
        write(&light.join("max_brightness"), top);
        write(&light.join("actual_brightness"), level);
    }
    symlink(
        &connector,
        root.join("sys/class/backlight/amdgpu_bl1/device"),
    )
    .unwrap();
    let led = root.join("sys/class/leds/asus::kbd_backlight_1");
    write(&led.join("brightness"), "2\n");
    write(&led.join("max_brightness"), "3\n");
}

#[test]
fn idle_dimming_on_a_laptop_with_a_second_backlight() {
    let root = scratch("sys-idle");
    let run = scratch("run-idle");
    let bin = scratch("bin-idle");
    make_two_gpu_tree(&root);
    common::logging_script(&bin, "brightnessctl", "");
    let core = start_display(
        &["--modules", "display"],
        &run,
        &[
            ("MARS_SYSROOT", root.to_str().unwrap()),
            ("PATH", format!("{}:/usr/bin", bin.display()).as_str()),
        ],
    );
    let shown = snap(&core.socket(), "display");
    assert_eq!(shown["backlight"]["device"], "amdgpu_bl1");
    assert_eq!(shown["kbd"], json!({"level": 2, "max": 3}));
    let mut ui = core.client(Role::Ui);
    for light in ["screen", "keyboard", "screen"] {
        ui.call("display.dim", json!({"light": light}))
            .unwrap()
            .unwrap();
    }
    let wrong = ui.call("display.dim", json!({"light": "mouse"})).unwrap();
    assert_eq!(wrong.unwrap_err().code, "bad_request");
    for _ in 0..2 {
        ui.call("display.undim", json!({})).unwrap().unwrap();
    }
    assert_eq!(
        common::calls(&bin),
        [
            "brightnessctl -q -d amdgpu_bl1 set 2400",
            "brightnessctl -q -d asus::kbd_backlight_1 set 0",
            "brightnessctl -q -d amdgpu_bl1 set 48000",
            "brightnessctl -q -d asus::kbd_backlight_1 set 2",
        ]
    );
    drop(core);
    remove_homes(&run);
    for dir in [root, run, bin] {
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_machine_without_lights_shows_none_and_dims_nothing() {
    let root = scratch("sys-bare");
    let run = scratch("run-bare");
    let bin = scratch("bin-bare");
    common::logging_script(&bin, "brightnessctl", "");
    let core = start_display(
        &["--modules", "display"],
        &run,
        &[
            ("MARS_SYSROOT", root.to_str().unwrap()),
            ("PATH", format!("{}:/usr/bin", bin.display()).as_str()),
        ],
    );
    assert_eq!(
        snap(&core.socket(), "display")["nightlight"]["running"],
        false
    );
    assert!(snap(&core.socket(), "display").get("backlight").is_none());
    let mut ui = core.client(Role::Ui);
    for light in ["screen", "keyboard"] {
        ui.call("display.dim", json!({"light": light}))
            .unwrap()
            .unwrap();
    }
    ui.call("display.undim", json!({})).unwrap().unwrap();
    let no_light = ui.call("display.kbd", json!({"level": 1})).unwrap();
    assert_eq!(no_light.unwrap_err().code, "failed");
    assert_eq!(common::calls(&bin), Vec::<String>::new());
    drop(core);
    remove_homes(&run);
    for dir in [root, run, bin] {
        fs::remove_dir_all(dir).unwrap();
    }
}

const BOOSTED_FROM_100: [i64; 8] = [170, 231, 283, 325, 358, 381, 395, 400];
const BACK_TO_100: [i64; 8] = [330, 269, 217, 175, 142, 119, 105, 100];

fn fake_brightnessctl(bin: &Path, root: &Path) {
    let file = backlight(root).join("brightness");
    let body = format!(
        "for word in \"$@\"; do last=$word; done\n\
         case \"$3:$last\" in intel_backlight:*[!0-9]*) ;; intel_backlight:*) echo $last > {} ;; esac\n",
        file.display()
    );
    common::script_logging_when_done(bin, "brightnessctl", &body);
}

fn calls_since(bin: &Path, from: usize) -> Vec<String> {
    common::calls(bin)[from..].to_vec()
}

fn set_values(values: &[i64]) -> Vec<String> {
    values
        .iter()
        .map(|value| format!("brightnessctl -q -d intel_backlight set {value}"))
        .collect()
}

fn steps_and_keyboard(root: &Path, ui: &mut Client, bin: &Path) {
    ui.call("display.brightness", json!({"step": "up"}))
        .unwrap()
        .unwrap();
    ui.call("display.brightness", json!({"step": "-10"}))
        .unwrap()
        .unwrap();
    write(&backlight(root).join("brightness"), "4\n");
    ui.call("display.brightness", json!({"step": "down"}))
        .unwrap()
        .unwrap();
    let wrong = ui.call("display.brightness", json!({"step": "x"})).unwrap();
    assert_eq!(wrong.unwrap_err().code, "bad_request");
    ui.call("display.kbd", json!({"level": 3}))
        .unwrap()
        .unwrap();
    assert_eq!(
        common::calls(bin),
        [
            "brightnessctl -q -d intel_backlight --min-value=4 set +5%",
            "brightnessctl -q -d intel_backlight --min-value=4 set 10%-",
            "brightnessctl -q -d samsung-galaxybook::kbd_backlight set 3",
        ]
    );
}

fn boost_goes_up_and_back(root: &Path, ui: &mut Client, bin: &Path) {
    write(&backlight(root).join("brightness"), "100\n");
    let from = common::calls(bin).len();
    ui.call("display.boost", json!({"on": true}))
        .unwrap()
        .unwrap();
    eventually(GIVES_UP_AFTER, || calls_since(bin, from).len() == 8);
    assert_eq!(calls_since(bin, from), set_values(&BOOSTED_FROM_100));
    ui.call("display.boost", json!({"on": false}))
        .unwrap()
        .unwrap();
    eventually(GIVES_UP_AFTER, || calls_since(bin, from).len() == 16);
    assert_eq!(calls_since(bin, from)[8..], set_values(&BACK_TO_100));
}

fn boost_leaves_a_brightness_set_meanwhile(root: &Path, ui: &mut Client, bin: &Path) {
    let from = common::calls(bin).len();
    ui.call("display.boost", json!({"on": true}))
        .unwrap()
        .unwrap();
    eventually(GIVES_UP_AFTER, || calls_since(bin, from).len() == 8);
    write(&backlight(root).join("brightness"), "250\n");
    ui.call("display.boost", json!({"on": false}))
        .unwrap()
        .unwrap();
    thread::sleep(Duration::from_millis(400));
    assert_eq!(calls_since(bin, from).len(), 8);
}

fn boost_ends_when_the_ui_goes(core: &Core, root: &Path, bin: &Path) {
    write(&backlight(root).join("brightness"), "100\n");
    let from = common::calls(bin).len();
    let mut ui = core.client(Role::Ui);
    ui.call("ui.shown", json!({"surfaces": ["lightbox"]}))
        .unwrap()
        .unwrap();
    ui.call("display.boost", json!({"on": true}))
        .unwrap()
        .unwrap();
    eventually(GIVES_UP_AFTER, || calls_since(bin, from).len() == 8);
    drop(ui);
    eventually(GIVES_UP_AFTER, || calls_since(bin, from).len() == 16);
    assert_eq!(calls_since(bin, from)[8..], set_values(&BACK_TO_100));
}

#[test]
fn steps_keyboard_light_and_the_lightbox_boost() {
    let root = scratch("sys-boost");
    let run = scratch("run-boost");
    let bin = scratch("bin-boost");
    make_tree(&root);
    fake_brightnessctl(&bin, &root);
    let core = start_display(
        &["--modules", "display"],
        &run,
        &[
            ("MARS_SYSROOT", root.to_str().unwrap()),
            ("PATH", format!("{}:/usr/bin", bin.display()).as_str()),
        ],
    );
    let mut ui = core.client(Role::Ui);
    steps_and_keyboard(&root, &mut ui, &bin);
    boost_goes_up_and_back(&root, &mut ui, &bin);
    boost_leaves_a_brightness_set_meanwhile(&root, &mut ui, &bin);
    drop(ui);
    boost_ends_when_the_ui_goes(&core, &root, &bin);
    let observing = Core::start_with(
        &["--modules", "display", "--observe"],
        &[("MARS_SYSROOT", root.to_str().unwrap())],
    );
    let mut ui = observing.client(Role::Ui);
    for (verb, args) in [
        ("display.boost", json!({"on": true})),
        ("display.kbd", json!({"level": 1})),
        ("display.brightness", json!({"step": "up"})),
    ] {
        assert_eq!(ui.call(verb, args).unwrap().unwrap_err().code, "denied");
    }
    drop((core, observing));
    remove_homes(&run);
    for dir in [root, run, bin] {
        fs::remove_dir_all(dir).unwrap();
    }
}
