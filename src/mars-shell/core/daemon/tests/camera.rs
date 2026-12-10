#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use common::{Bus, BusKind, Core, eventually, remove_dir_if_present, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::{Value, json};

const SOON: Duration = Duration::from_secs(3);
const A_SAMPLE_LATER: Duration = Duration::from_secs(6);
const BUILTIN: &str = "acpi:OVTI02E1:00";
const WEBCAM: &str = "usb:046d:0825:A1B2";
const FAKE_GST_LAUNCH: &str = r#"#!/bin/sh
trap 'interrupted=1' INT
run=0
while [ -e "ROOM/gst/$run.args" ]; do run=$((run + 1)); done
for argument in "$@"; do printf '%s\n' "$argument"; done > "ROOM/gst/$run.args"
echo $$ > "ROOM/gst/$run.pid"
for argument in "$@"; do
    case "$argument" in
        location=*) out="${argument#location=}" ;;
        -e) clip=1 ;;
    esac
done
if [ -e ROOM/gst/fail ]; then
    : > "$out"
    echo "ERROR: from element /GstPipeline:pipeline0/GstV4l2Src:v4l2src0: Device '/dev/video9' is busy." >&2
    echo "Additional debug info:" >&2
    echo "Failed to set pipeline to PAUSED." >&2
    exit 1
fi
printf 'picture' > "$out"
[ -z "$clip" ] && exit 0
while [ -z "$interrupted" ] && [ ! -e ROOM/gst/die ]; do /usr/bin/sleep 0.05; done
if [ -n "$interrupted" ]; then
    printf ' finished' >> "$out"
    exit 0
fi
echo "ERROR: from element /GstPipeline:pipeline0/GstPulseSrc:pulsesrc0: Could not open audio device for recording." >&2
exit 1
"#;

#[derive(Default)]
struct Heard {
    snapshot: String,
    selected: Option<String>,
    refusals_left: u32,
    failing_sets: u32,
    watchers: Vec<UnixStream>,
    requests: Vec<String>,
}

impl Heard {
    fn told(&self) -> String {
        let keys_and_kinds: Vec<(&str, &str)> = self
            .snapshot
            .lines()
            .filter_map(|line| {
                let mut fields = line.strip_prefix("camera\t")?.split('\t');
                Some((fields.next()?, fields.next()?))
            })
            .collect();
        let chosen = self
            .selected
            .as_deref()
            .filter(|key| keys_and_kinds.iter().any(|(camera, _)| camera == key));
        let selected = chosen
            .or_else(|| {
                keys_and_kinds
                    .iter()
                    .find(|(_, kind)| *kind == "builtin")
                    .map(|(camera, _)| *camera)
            })
            .or_else(|| keys_and_kinds.first().map(|(camera, _)| *camera));
        let Some(selected) = selected else {
            return self.snapshot.clone();
        };
        let (off, rest) = self.snapshot.split_once('\n').unwrap();
        format!("{off}\nselected\t{selected}\n{rest}")
    }

    fn told_everyone(&mut self) {
        let told = self.told();
        self.watchers
            .retain_mut(|watcher| watcher.write_all(told.as_bytes()).is_ok());
    }
}

struct Service {
    socket: PathBuf,
    heard: Arc<Mutex<Heard>>,
}

fn answered(mut stream: UnixStream, heard: &Mutex<Heard>) {
    let mut line = String::new();
    BufReader::new(stream.try_clone().unwrap())
        .read_line(&mut line)
        .unwrap();
    let request = line.trim_end().to_string();
    let mut heard = heard.lock().unwrap();
    if request == "watch" {
        if heard.refusals_left > 0 {
            heard.refusals_left -= 1;
            return;
        }
        stream.write_all(heard.told().as_bytes()).unwrap();
        heard.watchers.push(stream);
        return;
    }
    let failing = request.starts_with("set\t") && heard.failing_sets > 0;
    let reply = match request.as_str() {
        _ if failing => {
            heard.failing_sets -= 1;
            "err\tthe camera is busy\n"
        }
        "off" => "ok\t1\n",
        "on" => "ok\t0\n",
        _ => "ok\n",
    };
    if let Some(camera) = request.strip_prefix("select\t") {
        heard.selected = Some(camera.to_string());
    }
    stream.write_all(reply.as_bytes()).ok();
    if request.starts_with("select\t") {
        heard.told_everyone();
    }
    heard.requests.push(request);
}

impl Service {
    fn says(&self, snapshot: &str) {
        let mut heard = self.heard.lock().unwrap();
        heard.snapshot = snapshot.to_string();
        heard.told_everyone();
    }

    fn refusals_left(&self) -> u32 {
        self.heard.lock().unwrap().refusals_left
    }

    fn notices(&self, line: &str) {
        let mut heard = self.heard.lock().unwrap();
        heard
            .watchers
            .retain_mut(|watcher| watcher.write_all(format!("{line}\n").as_bytes()).is_ok());
    }

    fn requests(&self) -> Vec<String> {
        self.heard.lock().unwrap().requests.clone()
    }

    fn fails_sets(&self, count: u32) {
        self.heard.lock().unwrap().failing_sets = count;
    }

    fn sets(&self) -> usize {
        self.requests()
            .iter()
            .filter(|request| request.starts_with("set\t"))
            .count()
    }

    fn last_set(&self) -> String {
        self.requests()
            .into_iter()
            .rfind(|request| request.starts_with("set\t"))
            .unwrap_or_default()
    }

    fn stops(self) {
        fs::remove_file(&self.socket).unwrap();
        for watcher in &self.heard.lock().unwrap().watchers {
            watcher.shutdown(Shutdown::Both).ok();
        }
    }
}

fn camera_line(key: &str, kind: &str, device: &str, live: bool, readers: u32) -> String {
    let engine = if kind == "builtin" { "intel" } else { "v4l2" };
    let effects = u8::from(kind == "builtin");
    let framing = if kind == "builtin" { "on" } else { "off" };
    format!(
        "camera\t{key}\t{kind}\t{key}\t{device}\t{}\t{readers}\t{effects}\t{engine}\t{framing}\n",
        u8::from(live)
    )
}

fn builtin(live: bool, readers: u32) -> String {
    camera_line(BUILTIN, "builtin", "/dev/video9", live, readers)
}

fn webcam(live: bool, readers: u32) -> String {
    camera_line(WEBCAM, "usb", "/dev/video10", live, readers)
}

fn snapshot(off: bool, cameras: &[String]) -> String {
    format!("off\t{}\n{}end\n", u8::from(off), cameras.concat())
}

struct Room {
    root: PathBuf,
}

impl Room {
    fn new(name: &str) -> Room {
        let root = env::temp_dir().join(format!("mars-core-camera-{}-{name}", process::id()));
        remove_dir_if_present(&root);
        for folder in ["run", "config/mars", "bin", "gst"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let fake = root.join("bin/gst-launch-1.0");
        fs::write(
            &fake,
            FAKE_GST_LAUNCH.replace("ROOM", root.to_str().unwrap()),
        )
        .unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        Room { root }
    }

    fn core(&self, extra: &[&str]) -> Core {
        self.core_of("camera", extra, &[])
    }

    fn core_of(&self, modules: &str, extra: &[&str], more_env: &[(&str, &str)]) -> Core {
        let mut args = vec!["--modules", modules];
        args.extend_from_slice(extra);
        let run = self.root.join("run");
        let config = self.root.join("config");
        let state = self.root.join("state");
        let bin = self.root.join("bin");
        let mut env = vec![
            ("PATH", bin.to_str().unwrap()),
            ("XDG_RUNTIME_DIR", run.to_str().unwrap()),
            ("XDG_CONFIG_HOME", config.to_str().unwrap()),
            ("XDG_STATE_HOME", state.to_str().unwrap()),
            ("MARS_SYSROOT", self.root.to_str().unwrap()),
            ("HYPRLAND_INSTANCE_SIGNATURE", "none"),
        ];
        env.extend_from_slice(more_env);
        Core::start_with(&args, &env)
    }

    fn service(&self, snapshot: &str) -> Service {
        self.service_refusing(0, snapshot)
    }

    fn service_refusing(&self, refusals: u32, snapshot: &str) -> Service {
        let folder = self.root.join("run/mars-camera");
        fs::create_dir_all(&folder).unwrap();
        let socket = folder.join("control");
        fs::remove_file(&socket).ok();
        let listener = UnixListener::bind(&socket).unwrap();
        let heard = Arc::new(Mutex::new(Heard {
            snapshot: snapshot.to_string(),
            refusals_left: refusals,
            ..Heard::default()
        }));
        let shared = Arc::clone(&heard);
        thread::spawn(move || {
            for stream in listener.incoming() {
                answered(stream.unwrap(), &shared);
            }
        });
        Service { socket, heard }
    }

    fn file(&self, name: &str) -> String {
        fs::read_to_string(self.root.join("config/mars").join(name)).unwrap_or_default()
    }

    fn add_process(&self, pid: u32, program: &str, holds: Option<&str>) {
        let folder = self.root.join("proc").join(pid.to_string());
        fs::create_dir_all(folder.join("fd")).unwrap();
        fs::write(folder.join("comm"), format!("{program}\n")).unwrap();
        let stat = format!("{pid} ({program}) S 1 {pid} {pid} 0 -1 0 0 0 0 0 250 70 0 0");
        fs::write(folder.join("stat"), stat).unwrap();
        if let Some(device) = holds {
            symlink(device, folder.join("fd/5")).unwrap();
        }
    }

    fn package_energy(&self, microjoules: u64) {
        let socket = self.root.join("run/mars/energy.sock");
        fs::create_dir_all(socket.parent().unwrap()).unwrap();
        let listener = UnixListener::bind(socket).unwrap();
        let reply = format!("intel-rapl:0 package-0 {microjoules} 262143328850\n");
        thread::spawn(move || {
            for stream in listener.incoming() {
                stream.unwrap().write_all(reply.as_bytes()).unwrap();
            }
        });
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        remove_dir_if_present(&self.root);
    }
}

fn state(core: &Core) -> Value {
    snap(&core.socket(), "camera")
}

fn first_state(core: &Core) -> Value {
    eventually(SOON, || state(core).get("on").is_some());
    state(core)
}

fn selected_state(core: &Core) -> Value {
    eventually(SOON, || state(core)["selected"] == BUILTIN);
    state(core)
}

fn following(core: &Core) -> Client {
    let mut follower = core.client(Role::Ctl);
    follower.sub(&["camera"]).unwrap().unwrap();
    follower
}

fn preset_names(state: &Value) -> Vec<String> {
    state["presets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|preset| preset["name"].as_str().unwrap().to_string())
        .collect()
}

fn refusal(ui: &mut Client, verb: &str, args: Value) -> String {
    ui.call(verb, args).unwrap().unwrap_err().code
}

#[test]
fn the_old_choices_move_to_the_builtin_camera_and_reach_the_service_when_it_comes() {
    let room = Room::new("start");
    fs::write(
        room.root.join("config/mars/settings.toml"),
        "[camera]\npreset = \"Warm\"\nfps = 24\neffects = false\norder = [\"Cool\"]\n\n[camera.values]\nwarmth = 35\nsaturation = 110\nskin = 20\nexposure = 9\n",
    )
    .unwrap();
    let core = room.core(&[]);
    let started = first_state(&core);
    assert_eq!(started["cameras"], json!([]));
    assert_eq!(started["selected"], Value::Null);
    assert_eq!(started["off"], false);
    assert_eq!(started["service"], false);
    assert_eq!(started["on"], false);
    assert_eq!(started["usage"], Value::Null);
    assert_eq!(started["fps_choices"], json!([30, 24, 15]));
    assert_eq!(
        started["ranges"]["saturation"],
        json!({"min": 0, "max": 200, "neutral": 100, "step": 1})
    );

    let service = room.service(&snapshot(false, &[builtin(false, 0), webcam(false, 0)]));
    let moved = selected_state(&core);
    assert_eq!(moved["values"]["exposure"], 3, "clamped to the range");
    assert_eq!(moved["values"]["contrast"], 100);
    assert_eq!(moved["fps"], 24);
    assert_eq!(moved["preset"], "Warm");
    assert_eq!(moved["edited"], true);
    assert_eq!(moved["flags"]["effects"], false);
    assert_eq!(moved["cameras"][1]["kind"], "usb");
    eventually(SOON, || {
        room.file("settings.toml").contains("[camera.cameras.")
    });
    let settings = room.file("settings.toml");
    assert!(
        settings.contains("[camera.cameras.\"acpi:OVTI02E1:00\"]"),
        "{settings}"
    );
    assert!(!settings.contains("[camera.values]"), "{settings}");
    assert!(settings.contains("order = [\"Cool\"]"), "{settings}");
    let flat = settings.split("[camera.").next().unwrap();
    assert!(!flat.contains("effects"), "{settings}");
    eventually(SOON, || !service.last_set().is_empty());
    let set = service.last_set();
    assert!(
        set.starts_with("set\tacpi:OVTI02E1:00\texposure=3\t"),
        "{set}"
    );
    assert!(
        set.contains("\twarmth=35\t") && set.ends_with("\tfps=24\tmirror=0\teffects=0"),
        "{set}"
    );
    assert!(
        !service
            .requests()
            .iter()
            .any(|request| request.starts_with(&format!("set\t{WEBCAM}"))),
        "a camera with no choices gets none"
    );
    assert!(!room.root.join("config/mars/camera.conf").exists());
}

#[test]
fn a_cameras_own_table_is_shown_and_sent_as_stored() {
    let room = Room::new("own-table");
    fs::write(
        room.root.join("config/mars/settings.toml"),
        format!("[camera.cameras.\"{BUILTIN}\"]\neffects = false\n"),
    )
    .unwrap();
    let service = room.service(&snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&[]);
    let shown = selected_state(&core);
    assert_eq!(shown["flags"]["effects"], false);
    assert_eq!(shown["flags"]["mirror"], false);
    assert_eq!(shown["flags"]["framing"], true);
    eventually(SOON, || !service.last_set().is_empty());
    let set = service.last_set();
    assert!(set.starts_with(&format!("set\t{BUILTIN}\t")), "{set}");
    assert!(set.ends_with("\tfps=30\tmirror=0\teffects=0"), "{set}");
}

#[test]
fn a_selected_camera_kept_in_settings_moves_to_the_service_once() {
    let room = Room::new("selected");
    fs::write(
        room.root.join("config/mars/settings.toml"),
        format!("[camera]\nselected = \"{WEBCAM}\"\norder = [\"Cool\"]\n"),
    )
    .unwrap();
    let service = room.service(&snapshot(false, &[builtin(false, 0), webcam(false, 0)]));
    let core = room.core(&[]);
    eventually(SOON, || state(&core)["selected"] == WEBCAM);
    let selects: Vec<String> = service
        .requests()
        .into_iter()
        .filter(|request| request.starts_with("select\t"))
        .collect();
    assert_eq!(selects, [format!("select\t{WEBCAM}")]);
    eventually(SOON, || !room.file("settings.toml").contains("selected"));
    let settings = room.file("settings.toml");
    assert!(!settings.contains("selected"), "{settings}");
    assert!(settings.contains("order = [\"Cool\"]"), "{settings}");
}

#[test]
fn a_selected_camera_that_isnt_there_is_kept_until_it_comes() {
    let room = Room::new("selected-later");
    fs::write(
        room.root.join("config/mars/settings.toml"),
        format!("[camera]\nselected = \"{WEBCAM}\"\n"),
    )
    .unwrap();
    let service = room.service(&snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&[]);
    selected_state(&core);
    assert!(room.file("settings.toml").contains("selected"));
    assert!(
        !service
            .requests()
            .iter()
            .any(|request| request.starts_with("select\t"))
    );

    service.says(&snapshot(false, &[builtin(false, 0), webcam(false, 0)]));
    eventually(SOON, || state(&core)["selected"] == WEBCAM);
    eventually(SOON, || !room.file("settings.toml").contains("selected"));
}

#[test]
fn without_a_builtin_camera_the_old_choices_move_to_the_selected_one() {
    let room = Room::new("flat-webcam");
    fs::write(
        room.root.join("config/mars/settings.toml"),
        "[camera]\nfps = 24\nmirror = true\n",
    )
    .unwrap();
    let service = room.service(&snapshot(false, &[webcam(false, 0)]));
    let core = room.core(&[]);
    eventually(SOON, || state(&core)["fps"] == 24);
    assert_eq!(state(&core)["flags"]["mirror"], true);
    let settings = room.file("settings.toml");
    assert!(
        settings.contains(&format!("[camera.cameras.\"{WEBCAM}\"]")),
        "{settings}"
    );
    eventually(SOON, || {
        service.last_set().starts_with(&format!("set\t{WEBCAM}\t"))
    });
}

#[test]
fn a_choice_the_service_failed_to_take_is_sent_again_with_the_next_snapshot() {
    let room = Room::new("set-failed");
    let service = room.service(&snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&[]);
    selected_state(&core);
    service.fails_sets(1);
    let mut ui = core.client(Role::Ui);
    ui.call("camera.set", json!({"mirror": true}))
        .unwrap()
        .unwrap();
    eventually(SOON, || service.sets() == 1);
    eventually(SOON, || {
        service.says(&snapshot(false, &[builtin(false, 0)]));
        service.sets() == 2
    });
    assert!(service.last_set().ends_with("\tmirror=1"));
}

#[test]
fn a_camera_whose_stream_failed_says_so_and_names_no_source() {
    let room = Room::new("stream-failed");
    let failed =
        format!("camera\t{BUILTIN}\tbuiltin\tBuilt-in Camera\t/dev/video9\t1\t1\t1\tfailed\n");
    let _service = room.service(&snapshot(false, &[failed]));
    let core = room.core(&[]);
    let restarting = selected_state(&core);
    assert_eq!(restarting["cameras"][0]["engine"], "failed");
    assert_eq!(restarting["on"], true);
    assert_eq!(restarting["source"], Value::Null);
}

#[test]
fn a_service_that_refuses_at_first_is_tried_again_after_a_while() {
    let room = Room::new("refusing");
    let service = room.service_refusing(2, &snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&[]);
    eventually(Duration::from_secs(8), || {
        state(&core)["selected"] == BUILTIN
    });
    assert_eq!(service.refusals_left(), 0);
    assert_eq!(state(&core)["service"], true);
}

#[test]
fn a_snapshot_cut_short_never_mixes_into_the_next() {
    let room = Room::new("cut-short");
    let service = room.service(&snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&[]);
    selected_state(&core);
    service.notices(&format!(
        "off\t0\nselected\t{BUILTIN}\n{}",
        builtin(true, 1).trim_end()
    ));
    service.says(&snapshot(true, &[webcam(false, 0)]));
    eventually(SOON, || state(&core)["off"] == true);
    let cameras = state(&core)["cameras"].clone();
    assert_eq!(cameras.as_array().unwrap().len(), 1, "{cameras}");
    assert_eq!(cameras[0]["key"], WEBCAM);
    assert_eq!(state(&core)["selected"], WEBCAM);
}

fn blocked_notes(observing: bool) -> Vec<Value> {
    let room = Room::new(if observing {
        "blocked-observing"
    } else {
        "blocked"
    });
    let bus = Bus::start(BusKind::Session);
    let service = room.service(&snapshot(true, &[builtin(false, 0), webcam(false, 0)]));
    let extra: &[&str] = if observing {
        &["--observe", "--allow", "notify"]
    } else {
        &[]
    };
    let core = room.core_of(
        "camera,notify",
        extra,
        &[("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str())],
    );
    eventually(SOON, || snap(&core.socket(), "notify")["server"] == "owned");
    eventually(SOON, || state(&core)["off"] == true);
    service.notices(&format!("notice\tblocked\t{WEBCAM}"));
    service.says(&snapshot(true, &[builtin(false, 0)]));
    eventually(SOON, || {
        state(&core)["cameras"].as_array().unwrap().len() == 1
    });
    if !observing {
        eventually(SOON, || {
            !snap(&core.socket(), "notify.list")
                .as_array()
                .unwrap()
                .is_empty()
        });
    }
    snap(&core.socket(), "notify.list")
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn an_app_opening_a_camera_while_off_is_told_by_an_acting_core_only() {
    let notes = blocked_notes(false);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0]["summary"], "Camera is off");
    assert_eq!(
        notes[0]["body"],
        format!("An app opened {WEBCAM}. Press the camera key to turn it on.")
    );
    assert_eq!(blocked_notes(true), Vec::<Value>::new());
}

#[test]
fn flags_are_set_saved_and_pushed() {
    let room = Room::new("flags");
    let service = room.service(&snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&[]);
    selected_state(&core);
    let mut ui = core.client(Role::Ui);
    ui.call("camera.set", json!({"values": {"warmth": 10}}))
        .unwrap()
        .unwrap();

    ui.call("camera.set", json!({"mirror": true, "effects": false}))
        .unwrap()
        .unwrap();
    let mirrored = state(&core);
    assert_eq!(mirrored["flags"]["mirror"], true);
    assert_eq!(mirrored["flags"]["effects"], false);
    assert_eq!(
        mirrored["flags"]["framing"], true,
        "the choice, while effects are off"
    );
    assert_eq!(
        mirrored["values"]["warmth"], 10,
        "mirroring keeps the values"
    );
    assert!(room.file("settings.toml").contains("mirror = true\n"));
    assert!(room.file("settings.toml").contains("effects = false\n"));
    eventually(SOON, || {
        service.last_set().ends_with("\tmirror=1\teffects=0")
    });
    ui.call("camera.set", json!({"framing": false}))
        .unwrap()
        .unwrap();
    assert!(room.file("settings.toml").contains("framing = false\n"));
    assert_eq!(state(&core)["flags"]["framing"], false);
    eventually(SOON, || {
        service.last_set().ends_with("\teffects=0\tframing=0")
    });
    ui.call("camera.preset", json!({"name": "Natural"}))
        .unwrap()
        .unwrap();
    assert_eq!(
        state(&core)["flags"]["mirror"],
        true,
        "a preset doesn't unmirror"
    );
}

#[test]
fn values_are_set_clamped_saved_and_pushed_and_bad_ones_are_refused() {
    let room = Room::new("set");
    let service = room.service(&snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&[]);
    let natural = selected_state(&core);
    assert_eq!(natural["preset"], "Natural");
    assert_eq!(natural["edited"], false);
    assert_eq!(
        natural["flags"]["effects"], true,
        "unchosen: the builtin camera's default"
    );
    assert_eq!(natural["flags"]["framing"], true);

    let mut ui = core.client(Role::Ui);
    ui.call(
        "camera.set",
        json!({"values": {"warmth": 10.4, "denoise": 400}, "fps": 15}),
    )
    .unwrap()
    .unwrap();
    let set = state(&core);
    assert_eq!(set["values"]["warmth"], 10);
    assert_eq!(set["values"]["denoise"], 100);
    assert_eq!(set["fps"], 15);
    assert_eq!(set["preset"], "Natural");
    assert_eq!(set["edited"], true);
    let saved = room.file("settings.toml");
    assert!(saved.contains("warmth = 10\n"), "{saved}");
    assert!(saved.contains("fps = 15\n"), "{saved}");
    eventually(SOON, || {
        let pushed = service.last_set();
        pushed.contains("\tdenoise=100\t") && pushed.contains("\tfps=15\t")
    });

    for wrong in [
        json!({}),
        json!({"mirror": 1}),
        json!({"effects": "yes"}),
        json!({"framing": 1}),
        json!({"fps": 20}),
        json!({"values": {"glow": 1}}),
        json!({"values": {"warmth": "warm"}}),
        json!({"values": 3}),
    ] {
        assert_eq!(
            refusal(&mut ui, "camera.set", wrong.clone()),
            "bad_request",
            "{wrong}"
        );
    }
}

#[test]
fn without_a_camera_there_is_nothing_to_set() {
    let room = Room::new("none");
    let core = room.core(&[]);
    first_state(&core);
    let mut ui = core.client(Role::Ui);
    let refused = ui
        .call("camera.set", json!({"fps": 15}))
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (refused.code.as_str(), refused.msg.as_str()),
        ("unavailable", "there's no camera")
    );
    assert_eq!(
        refusal(&mut ui, "camera.switch", json!({"on": false})),
        "unavailable"
    );
}

#[test]
fn own_presets_are_saved_arranged_and_forgotten() {
    let room = Room::new("presets");
    let _service = room.service(&snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&[]);
    selected_state(&core);
    let mut ui = core.client(Role::Ui);
    ui.call("camera.set", json!({"values": {"brightness": 20}}))
        .unwrap()
        .unwrap();
    ui.call("camera.save", json!({"name": " Desk "}))
        .unwrap()
        .unwrap();
    let saved = state(&core);
    assert_eq!(saved["preset"], "Desk");
    assert_eq!(saved["edited"], false);
    let desk = saved["presets"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(desk["name"], "Desk");
    assert_eq!(desk["own"], true);
    assert_eq!(desk["values"]["brightness"], 20);
    assert_eq!(desk["fps"], 30);
    assert_eq!(
        refusal(&mut ui, "camera.save", json!({"name": "natural"})),
        "exists"
    );
    assert_eq!(
        refusal(&mut ui, "camera.save", json!({"name": "  "})),
        "bad_request"
    );

    desk_is_arranged_then_forgotten(&room, &core, &mut ui);
}

fn desk_is_arranged_then_forgotten(room: &Room, core: &Core, ui: &mut Client) {
    let arrange = json!({"preset": "Desk", "before": "Natural"});
    ui.call("camera.arrange", arrange).unwrap().unwrap();
    ui.call("camera.arrange", json!({"preset": "Soft"}))
        .unwrap()
        .unwrap();
    let arranged = preset_names(&state(core));
    assert_eq!(arranged.first().map(String::as_str), Some("Desk"));
    assert_eq!(arranged.last().map(String::as_str), Some("Soft"));
    assert_eq!(
        refusal(ui, "camera.arrange", json!({"preset": "Gone"})),
        "not_found"
    );

    assert_eq!(
        refusal(ui, "camera.forget", json!({"name": "Soft"})),
        "bad_request"
    );
    assert_eq!(
        refusal(ui, "camera.forget", json!({"name": "Gone"})),
        "not_found"
    );
    ui.call("camera.forget", json!({"name": "Desk"}))
        .unwrap()
        .unwrap();
    let forgotten = state(core);
    assert!(!preset_names(&forgotten).contains(&"Desk".to_string()));
    assert!(
        !room.file("settings.toml").contains("preset = \"Desk\""),
        "no camera keeps a forgotten preset chosen"
    );
    assert_eq!(
        forgotten["preset"],
        Value::Null,
        "brightness 20 is no preset's"
    );
    assert_eq!(forgotten["edited"], true);
    let settings = room.file("settings.toml");
    assert!(!settings.contains("[camera.presets.Desk]"), "{settings}");
    assert!(!settings.contains("\"Desk\","), "{settings}");
}

#[test]
fn a_built_in_preset_brings_its_values_and_frame_rate() {
    let room = Room::new("built-in");
    let service = room.service(&snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&[]);
    selected_state(&core);
    let mut ui = core.client(Role::Ui);
    ui.call("camera.set", json!({"values": {"brightness": 20}}))
        .unwrap()
        .unwrap();
    ui.call("camera.preset", json!({"name": "Less grain"}))
        .unwrap()
        .unwrap();
    let dim = state(&core);
    assert_eq!(dim["preset"], "Less grain");
    assert_eq!(dim["edited"], false);
    assert_eq!(dim["fps"], 15);
    assert_eq!(dim["values"]["shadows"], 100);
    assert_eq!(dim["values"]["brightness"], 0);
    eventually(SOON, || service.last_set().contains("\tfps=15\t"));
    assert_eq!(
        refusal(&mut ui, "camera.preset", json!({"name": "Gone"})),
        "not_found"
    );
}

#[test]
fn each_camera_keeps_its_own_choices_and_one_is_selected() {
    let room = Room::new("select");
    let service = room.service(&snapshot(false, &[webcam(false, 0), builtin(false, 0)]));
    let core = room.core(&[]);
    selected_state(&core);
    let mut ui = core.client(Role::Ui);
    ui.call("camera.set", json!({"values": {"warmth": 50}}))
        .unwrap()
        .unwrap();
    ui.call("camera.select", json!({"key": WEBCAM}))
        .unwrap()
        .unwrap();
    let webcam_chosen = state(&core);
    assert_eq!(webcam_chosen["selected"], WEBCAM);
    assert_eq!(
        webcam_chosen["values"]["warmth"], 0,
        "the webcam's own values"
    );
    assert!(service.requests().contains(&format!("select\t{WEBCAM}")));
    assert!(!room.file("settings.toml").contains("selected"));
    ui.call("camera.set", json!({"effects": true}))
        .unwrap()
        .unwrap();
    eventually(SOON, || {
        service.last_set().starts_with("set\tusb:046d:0825:A1B2\t")
    });
    assert_eq!(
        refusal(&mut ui, "camera.select", json!({"key": "usb:dead:beef:0"})),
        "not_found"
    );

    let switched = ui.call("camera.switch", json!({"on": false})).unwrap();
    assert_eq!(switched.unwrap(), json!({"off": true}));
    assert_eq!(service.requests().last().map(String::as_str), Some("off"));
    assert_eq!(
        refusal(&mut ui, "camera.switch", json!({"on": "no"})),
        "bad_request"
    );
    service.says(&snapshot(true, &[webcam(false, 0), builtin(false, 0)]));
    eventually(SOON, || state(&core)["off"] == true);
    service.notices(&format!("notice\tblocked\t{BUILTIN}"));
    service.says(&snapshot(false, &[builtin(false, 0)]));
    eventually(SOON, || state(&core)["selected"] == BUILTIN);
    assert_eq!(
        state(&core)["values"]["warmth"],
        50,
        "the webcam left: back to the builtin one"
    );
}

#[test]
fn a_service_that_restarts_is_found_again_and_given_the_choices_again() {
    let room = Room::new("restart-service");
    let service = room.service(&snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&[]);
    selected_state(&core);
    let mut ui = core.client(Role::Ui);
    ui.call("camera.set", json!({"mirror": true}))
        .unwrap()
        .unwrap();
    service.stops();
    eventually(SOON, || state(&core)["cameras"] == json!([]));
    assert_eq!(state(&core)["selected"], Value::Null);

    let again = room.service(&snapshot(false, &[builtin(false, 0)]));
    eventually(SOON, || state(&core)["selected"] == BUILTIN);
    eventually(SOON, || again.last_set().ends_with("\tmirror=1"));
}

#[test]
fn the_cameras_facts_follow_the_service_and_power_is_sampled_only_while_on() {
    let room = Room::new("live");
    room.package_energy(1_000_000);
    room.add_process(5_000_200, "ffmpeg", Some("/dev/video9"));
    room.add_process(5_000_250, "obs", Some("/dev/video10"));
    room.add_process(5_000_300, "bash", None);
    let service = room.service(&snapshot(false, &[builtin(false, 1), webcam(false, 0)]));
    let core = room.core(&[]);
    assert_eq!(selected_state(&core)["on"], false);
    let _follower = following(&core);
    eventually(SOON, || {
        state(&core)["cameras"][0]["apps"] == json!(["ffmpeg"])
    });

    service.says(&snapshot(false, &[builtin(true, 2), webcam(true, 1)]));
    eventually(SOON, || {
        let now = state(&core);
        now["on"] == true && now["cameras"][1]["apps"] == json!(["obs"])
    });
    let on = state(&core);
    assert_eq!(on["source"], "intel");
    assert_eq!(on["cameras"][0]["apps"], json!(["ffmpeg"]));
    assert_eq!(on["cameras"][0]["readers"], 2);
    assert_eq!(on["cameras"][0]["device"], "/dev/video9");
    assert_eq!(on["cameras"][0]["framing"], "on");
    assert_eq!(on["cameras"][1]["apps"], json!(["obs"]));
    assert_eq!(on["usage"], Value::Null, "one sample makes no usage yet");

    eventually(A_SAMPLE_LATER, || state(&core)["usage"] != Value::Null);
    assert_eq!(state(&core)["usage"], json!({"watts": 0.0}));

    service.says(&snapshot(true, &[builtin(false, 0), webcam(false, 0)]));
    eventually(SOON, || state(&core)["on"] == false);
    let off = state(&core);
    assert_eq!(off["source"], Value::Null);
    assert_eq!(off["usage"], Value::Null);
    assert_eq!(off["off"], true);
}

fn watched_by(line: &str, viewers: &str) -> String {
    format!("{}\t{viewers}\n", line.trim_end())
}

fn using(core: &Core) -> Vec<(Value, bool)> {
    snap(&core.socket(), "camera.in_use")["apps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|app| (app["name"].clone(), app["live"].as_bool().unwrap()))
        .collect()
}

#[test]
fn an_app_reading_a_camera_is_shown_to_whoever_asks_and_held_after_it_stops() {
    let room = Room::new("in-use");
    room.add_process(5_000_200, "ffmpeg", Some("/dev/video9"));
    let service = room.service(&snapshot(false, &[watched_by(&builtin(false, 0), "")]));
    let core = room.core(&[]);
    selected_state(&core);
    assert!(
        using(&core).is_empty(),
        "a camera only held open isn't read"
    );

    service.says(&snapshot(false, &[watched_by(&builtin(true, 1), "")]));
    eventually(SOON, || using(&core) == [(json!("ffmpeg"), true)]);
    let shown = snap(&core.socket(), "camera.in_use");
    assert_eq!(shown["apps"][0]["cameras"], json!([BUILTIN]));

    service.says(&snapshot(true, &[watched_by(&builtin(false, 1), "")]));
    eventually(SOON, || using(&core) == [(json!("ffmpeg"), false)]);
    eventually(A_SAMPLE_LATER, || using(&core).is_empty());
    let after = snap(&core.socket(), "camera.in_use");
    assert_eq!(after["recent"][0]["name"], "ffmpeg");
    assert_eq!(after["off"], true);
}

#[test]
fn a_reader_nobody_can_name_is_still_shown() {
    let room = Room::new("unnamed");
    room.add_process(5_000_200, "ffmpeg", Some("/dev/video9"));
    let service = room.service(&snapshot(false, &[watched_by(&builtin(true, 2), "")]));
    let core = room.core(&[]);
    eventually(SOON, || {
        using(&core) == [(json!("ffmpeg"), true), (Value::Null, true)]
    });
    service.says(&snapshot(false, &[watched_by(&builtin(true, 1), "")]));
    eventually(SOON, || {
        using(&core) == [(json!("ffmpeg"), true), (Value::Null, false)]
    });
}

#[test]
fn a_shown_reader_stays_lit_however_often_the_service_speaks() {
    let room = Room::new("chatty");
    let service = room.service(&snapshot(false, &[watched_by(&builtin(true, 1), "")]));
    let core = room.core(&[]);
    eventually(SOON, || using(&core) == [(Value::Null, true)]);
    for readers in 0..20 {
        let others = webcam(false, readers % 2);
        service.says(&snapshot(
            false,
            &[watched_by(&builtin(true, 1), ""), watched_by(&others, "")],
        ));
        thread::sleep(Duration::from_millis(50));
        assert_eq!(using(&core), [(Value::Null, true)]);
    }
}

#[test]
fn an_app_that_takes_over_a_camera_unannounced_is_shown() {
    let room = Room::new("taken-over");
    room.add_process(5_000_200, "ffmpeg", Some("/dev/video9"));
    let _service = room.service(&snapshot(false, &[watched_by(&builtin(true, 1), "")]));
    let core = room.core(&[]);
    eventually(SOON, || using(&core) == [(json!("ffmpeg"), true)]);
    fs::remove_dir_all(room.root.join("proc/5000200")).unwrap();
    room.add_process(5_000_201, "mpv", Some("/dev/video9"));
    eventually(A_SAMPLE_LATER, || {
        using(&core).contains(&(json!("mpv"), true))
    });
}

#[test]
fn a_preview_by_another_program_than_the_shell_counts() {
    let room = Room::new("previewed");
    let previewer = format!("{}", process::id());
    let service = room.service(&snapshot(
        false,
        &[watched_by(&builtin(true, 1), &previewer)],
    ));
    let core = room.core(&[]);
    eventually(SOON, || using(&core).len() == 1);
    service.says(&snapshot(
        false,
        &[watched_by(&builtin(true, 1), "5000900")],
    ));
    eventually(SOON, || using(&core).contains(&(Value::Null, true)));
}

#[test]
fn an_older_service_that_names_no_previews_lights_nothing_by_itself() {
    let room = Room::new("older-service");
    let _service = room.service(&snapshot(false, &[builtin(true, 1)]));
    let core = room.core(&[]);
    eventually(SOON, || state(&core)["on"] == true);
    thread::sleep(Duration::from_secs(1));
    assert!(using(&core).is_empty());
}

#[test]
fn an_observing_core_shows_the_choices_and_writes_or_pushes_nothing() {
    let room = Room::new("observing");
    fs::write(
        room.root.join("config/mars/settings.toml"),
        "[camera]\nfps = 24\n",
    )
    .unwrap();
    let service = room.service(&snapshot(false, &[builtin(false, 0)]));
    let core = room.core(&["--observe"]);
    assert_eq!(selected_state(&core)["preset"], "Natural");
    let mut ui = core.client(Role::Ui);
    assert_eq!(refusal(&mut ui, "camera.set", json!({"fps": 15})), "denied");
    assert_eq!(
        refusal(&mut ui, "camera.switch", json!({"on": true})),
        "denied"
    );
    assert_eq!(room.file("settings.toml"), "[camera]\nfps = 24\n");
    assert!(service.requests().is_empty());
}

impl Room {
    fn runs(&self) -> Vec<Vec<String>> {
        (0..)
            .map_while(|run| fs::read_to_string(self.root.join(format!("gst/{run}.args"))).ok())
            .map(|args| args.lines().map(ToString::to_string).collect())
            .collect()
    }

    fn started(&self, run: usize) -> u32 {
        let pid_file = self.root.join(format!("gst/{run}.pid"));
        eventually(SOON, || {
            fs::read_to_string(&pid_file).is_ok_and(|pid| pid.ends_with('\n'))
        });
        fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    fn gst_will(&self, what: &str) {
        fs::write(self.root.join("gst").join(what), "").unwrap();
    }
}

fn captures(core: &Core) -> PathBuf {
    core.dir.join("cache/mars/camera")
}

fn path_in(answer: &Value) -> PathBuf {
    PathBuf::from(answer["path"].as_str().unwrap())
}

fn file_names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn is_named_like(path: &Path, stem: &str, extension: &str) -> bool {
    let name = path.file_name().unwrap().to_string_lossy();
    let Some(time) = name
        .strip_prefix(&format!("{stem} "))
        .and_then(|rest| rest.strip_suffix(&format!(".{extension}")))
    else {
        return false;
    };
    let shape = time.replace(|c: char| c.is_ascii_digit(), "0");
    shape == "0000-00-00 00.00.00"
}

fn recording(core: &Core) -> bool {
    state(core)["recording"] == true
}

const STILL_PIPELINE: &str = "-q v4l2src device=/dev/video9 num-buffers=1 ! videoconvert ! \
    jpegenc quality=92 ! filesink";
const CLIP_PIPELINE: &str = "-q -e v4l2src device=/dev/video9 ! videoconvert ! vapostproc ! \
    video/x-raw(memory:VAMemory),width=1280,height=720 ! vah264enc bitrate=2500 key-int-max=60 ! \
    h264parse ! mux. pulsesrc ! audioconvert ! audioresample ! fdkaacenc bitrate=96000 ! mux. \
    mp4mux name=mux faststart=true ! filesink";

fn arguments(pipeline: &str, file: &Path) -> Vec<String> {
    let mut arguments: Vec<String> = pipeline.split_whitespace().map(String::from).collect();
    arguments.push(format!("location={}", file.display()));
    arguments
}

#[test]
fn nothing_is_captured_without_a_picture_or_with_the_wrong_words() {
    let room = Room::new("refused");
    let core = room.core(&[]);
    assert_eq!(first_state(&core)["recording"], false);
    let mut ui = core.client(Role::Ui);
    for verb in ["camera.snap", "camera.record"] {
        let none = ui.call(verb, json!({"on": true})).unwrap().unwrap_err();
        assert_eq!(
            (none.code.as_str(), none.msg.as_str()),
            ("unavailable", "there's no camera")
        );
    }
    let service = room.service(&snapshot(false, &[builtin(false, 0)]));
    selected_state(&core);
    for verb in ["camera.snap", "camera.record"] {
        let idle = ui.call(verb, json!({"on": true})).unwrap().unwrap_err();
        assert_eq!(
            (idle.code.as_str(), idle.msg.as_str()),
            ("unavailable", "the camera isn't on")
        );
    }
    service.says(&snapshot(true, &[builtin(false, 0)]));
    eventually(SOON, || state(&core)["off"] == true);
    for verb in ["camera.snap", "camera.record"] {
        let off = ui.call(verb, json!({"on": true})).unwrap().unwrap_err();
        assert_eq!(off.code, "unavailable");
        assert_eq!(off.msg, "the camera is off (the camera key)");
    }
    let none = ui
        .call("camera.record", json!({"on": false, "keep": true}))
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (none.code.as_str(), none.msg.as_str()),
        ("not_found", "no clip is recording")
    );
    for wrong in [json!({}), json!({"on": 1}), json!({"on": false})] {
        assert_eq!(
            refusal(&mut ui, "camera.record", wrong.clone()),
            "bad_request",
            "{wrong}"
        );
    }
    assert!(room.runs().is_empty());
}

#[test]
fn a_photo_is_taken_from_the_selected_camera_after_day_old_captures_are_pruned() {
    let room = Room::new("snap");
    let _service = room.service(&snapshot(false, &[webcam(true, 1), builtin(true, 1)]));
    let core = room.core(&[]);
    eventually(SOON, || state(&core)["on"] == true);
    let folder = captures(&core);
    fs::create_dir_all(&folder).unwrap();
    let stale = folder.join("Photo sent yesterday.jpg");
    let fresh = folder.join("Photo sent just now.jpg");
    fs::write(&stale, "old").unwrap();
    fs::write(&fresh, "new").unwrap();
    let two_days_ago = SystemTime::now() - Duration::from_hours(48);
    let stale_file = File::options().write(true).open(&stale).unwrap();
    stale_file.set_modified(two_days_ago).unwrap();
    let mut ui = core.client(Role::Ui);

    let photo = path_in(&ui.call("camera.snap", json!({})).unwrap().unwrap());
    assert_eq!(photo.parent(), Some(folder.as_path()));
    assert!(is_named_like(&photo, "Photo", "jpg"), "{}", photo.display());
    assert_eq!(fs::read_to_string(&photo).unwrap(), "picture");
    assert!(!stale.exists(), "a day-old capture is pruned");
    assert!(fresh.exists());
    assert_eq!(room.runs(), [arguments(STILL_PIPELINE, &photo)]);

    room.gst_will("fail");
    let failed = ui.call("camera.snap", json!({})).unwrap().unwrap_err();
    assert_eq!(failed.code, "failed");
    assert_eq!(failed.msg, "Device '/dev/video9' is busy.");
    let photo_name = photo.file_name().unwrap().to_string_lossy();
    assert_eq!(
        file_names(&folder),
        [photo_name.as_ref(), "Photo sent just now.jpg"],
        "the failed photo leaves no file"
    );
}

#[test]
fn a_kept_clip_is_finished_by_eos_and_a_dropped_one_is_deleted() {
    let room = Room::new("record");
    let _service = room.service(&snapshot(false, &[builtin(true, 1)]));
    let core = room.core(&[]);
    eventually(SOON, || state(&core)["on"] == true);
    let mut ui = core.client(Role::Ui);

    ui.call("camera.record", json!({"on": true}))
        .unwrap()
        .unwrap();
    assert!(recording(&core), "the state says so before the reply");
    room.started(0);
    let busy = ui
        .call("camera.record", json!({"on": true}))
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (busy.code.as_str(), busy.msg.as_str()),
        ("busy", "a clip is already recording")
    );
    let kept = ui.call("camera.record", json!({"on": false, "keep": true}));
    let video = path_in(&kept.unwrap().unwrap());
    assert!(!recording(&core));
    assert_eq!(video.parent(), Some(captures(&core).as_path()));
    assert!(is_named_like(&video, "Video", "mp4"), "{}", video.display());
    assert_eq!(
        fs::read_to_string(&video).unwrap(),
        "picture finished",
        "ended by EOS, not killed"
    );
    let video_name = video.file_name().unwrap().to_string_lossy();
    let unfinished = captures(&core).join(format!(".{video_name}"));
    assert_eq!(room.runs()[0], arguments(CLIP_PIPELINE, &unfinished));

    ui.call("camera.record", json!({"on": true}))
        .unwrap()
        .unwrap();
    room.started(1);
    let dropped = ui.call("camera.record", json!({"on": false, "keep": false}));
    assert_eq!(dropped.unwrap().unwrap(), json!({}));
    assert!(!recording(&core));
    assert_eq!(file_names(&captures(&core)), [video_name]);
}

#[test]
fn a_clip_nobody_else_watches_is_dropped() {
    let room = Room::new("dropped");
    room.add_process(5_000_200, "ffmpeg", Some("/dev/video9"));
    let service = room.service(&snapshot(false, &[builtin(true, 2)]));
    let core = room.core(&[]);
    eventually(SOON, || state(&core)["on"] == true);
    let _follower = following(&core);
    let mut ui = core.client(Role::Ui);

    ui.call("camera.record", json!({"on": true}))
        .unwrap()
        .unwrap();
    let capturing = room.started(0);
    let folder = room.root.join("proc").join(capturing.to_string());
    fs::create_dir_all(folder.join("fd")).unwrap();
    fs::write(folder.join("comm"), "gst-launch-1.0\n").unwrap();
    let stat = format!(
        "{capturing} (gst-launch-1.0) S {} {capturing} {capturing} 0",
        core.pid()
    );
    fs::write(folder.join("stat"), stat).unwrap();
    symlink("/dev/video9", folder.join("fd/5")).unwrap();
    service.says(&snapshot(false, &[builtin(true, 3)]));
    eventually(SOON, || state(&core)["cameras"][0]["readers"] == 3);
    assert!(recording(&core));
    assert_eq!(
        state(&core)["cameras"][0]["apps"],
        json!(["ffmpeg"]),
        "core's own capture is no other app"
    );

    service.says(&snapshot(false, &[builtin(true, 1)]));
    eventually(SOON, || !recording(&core));
    assert!(
        file_names(&captures(&core)).is_empty(),
        "the clip is deleted"
    );
    let mut apps: Vec<String> =
        serde_json::from_value(state(&core)["cameras"][0]["apps"].clone()).unwrap();
    apps.sort();
    assert_eq!(apps, ["ffmpeg", "gst-launch-1.0"], "no longer ours");

    service.says(&snapshot(false, &[builtin(true, 2)]));
    ui.call("camera.record", json!({"on": true}))
        .unwrap()
        .unwrap();
    room.started(1);
    service.says(&snapshot(true, &[builtin(false, 0)]));
    eventually(SOON, || !recording(&core));

    service.says(&snapshot(false, &[builtin(true, 1)]));
    eventually(SOON, || state(&core)["on"] == true);
    ui.call("camera.record", json!({"on": true}))
        .unwrap()
        .unwrap();
    room.gst_will("die");
    eventually(SOON, || !recording(&core));
    assert!(file_names(&captures(&core)).is_empty());
    assert_eq!(
        refusal(&mut ui, "camera.record", json!({"on": false, "keep": true})),
        "not_found"
    );
}

#[test]
fn a_clip_left_unfinished_is_removed_when_the_module_starts() {
    let room = Room::new("restart");
    let mut core = room.core(&[]);
    first_state(&core);
    let left = captures(&core).join(".Video 2026-11-21 01.30.12.mp4");
    let kept = captures(&core).join("Video 2026-11-21 01.29.00.mp4");
    fs::create_dir_all(captures(&core)).unwrap();
    fs::write(&left, "half").unwrap();
    fs::write(&kept, "whole").unwrap();
    core.restart();
    first_state(&core);
    eventually(SOON, || !left.exists());
    assert!(kept.exists());
}

#[test]
fn an_observing_core_takes_no_photo_and_records_nothing() {
    let room = Room::new("observing-capture");
    let _service = room.service(&snapshot(false, &[builtin(true, 1)]));
    let core = room.core(&["--observe"]);
    eventually(SOON, || state(&core)["on"] == true);
    let mut ui = core.client(Role::Ui);
    assert_eq!(refusal(&mut ui, "camera.snap", json!({})), "denied");
    assert_eq!(
        refusal(&mut ui, "camera.record", json!({"on": true})),
        "denied"
    );
    assert!(room.runs().is_empty());
    assert!(!recording(&core));
}
