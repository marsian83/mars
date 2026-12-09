#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::io::Read;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::Sender;
use std::thread;
use std::thread::JoinHandle;
use std::time::Duration;

use common::Core;
use common::eventually;
use common::snap;
use mars_core_proto::Role;
use serde_json::json;

const HEADER_BYTES: usize = 8;
const WORD_BYTES: usize = 4;

const DISPLAY: u32 = 1;
const REGISTRY: u32 = 2;
const SYNC_CALLBACK: u32 = 3;
const NOTIFIER: u32 = 4;
const NOTIFICATION: u32 = 5;

const NOTIFIER_GLOBAL_NAME: u32 = 12;
const LOCKED: u16 = 0;
const UNLOCKED: u16 = 1;

const ASKED_IN_ORDER: [(u32, u16); 4] = [(DISPLAY, 1), (DISPLAY, 0), (REGISTRY, 0), (NOTIFIER, 1)];

struct Request {
    object: u32,
    opcode: u16,
    args: Vec<u8>,
}

fn message(object: u32, opcode: u16, args: &[u8]) -> Vec<u8> {
    let size = u32::try_from(HEADER_BYTES + args.len()).unwrap();
    let mut bytes = object.to_ne_bytes().to_vec();
    bytes.extend_from_slice(&((size << 16) | u32::from(opcode)).to_ne_bytes());
    bytes.extend_from_slice(args);
    bytes
}

fn string(text: &str) -> Vec<u8> {
    let mut bytes = u32::try_from(text.len() + 1)
        .unwrap()
        .to_ne_bytes()
        .to_vec();
    bytes.extend_from_slice(text.as_bytes());
    bytes.push(0);
    bytes.resize(bytes.len().next_multiple_of(WORD_BYTES), 0);
    bytes
}

fn global(name: u32, interface: &str, version: u32) -> Vec<u8> {
    let mut args = name.to_ne_bytes().to_vec();
    args.extend(string(interface));
    args.extend_from_slice(&version.to_ne_bytes());
    message(REGISTRY, 0, &args)
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(bytes[at..at + WORD_BYTES].try_into().unwrap())
}

fn requests(stream: &mut UnixStream, count: usize) -> Vec<Request> {
    let mut found = Vec::new();
    let mut received = Vec::new();
    while found.len() < count {
        let mut chunk = [0u8; 1024];
        let read = stream.read(&mut chunk).unwrap();
        assert!(read > 0, "core hung up");
        received.extend_from_slice(&chunk[..read]);
        while received.len() >= HEADER_BYTES {
            let size = (word(&received, WORD_BYTES) >> 16) as usize;
            if received.len() < size {
                break;
            }
            let bytes: Vec<u8> = received.drain(..size).collect();
            found.push(Request {
                object: word(&bytes, 0),
                opcode: u16::try_from(word(&bytes, WORD_BYTES) & 0xffff).unwrap(),
                args: bytes[HEADER_BYTES..].to_vec(),
            });
        }
    }
    found
}

fn fake_compositor(
    listener: UnixListener,
    notifications: Receiver<u16>,
    seen: Sender<Vec<Request>>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut asked = requests(&mut stream, 2);
        let mut globals = global(9, "wl_seat", 7);
        globals.extend(global(NOTIFIER_GLOBAL_NAME, "hyprland_lock_notifier_v1", 1));
        globals.extend(message(SYNC_CALLBACK, 0, &0u32.to_ne_bytes()));
        stream.write_all(&globals).unwrap();
        asked.extend(requests(&mut stream, 2));
        seen.send(asked).unwrap();
        while let Ok(opcode) = notifications.recv() {
            stream
                .write_all(&message(NOTIFICATION, opcode, &[]))
                .unwrap();
        }
    })
}

fn locked(core: &Core) -> serde_json::Value {
    snap(&core.socket(), "session")["locked"].clone()
}

fn acting_verbs_are_denied(core: &Core) {
    let mut ui = core.client(Role::Ui);
    for verb in [
        "session.lock",
        "session.sleep",
        "session.logout",
        "session.reboot",
        "session.reboot_firmware",
        "session.poweroff",
        "session.hibernate",
    ] {
        assert_eq!(
            ui.call(verb, json!({})).unwrap().unwrap_err().code,
            "denied",
            "{verb}"
        );
    }
}

fn fresh_dir(dir: &Path) {
    fs::remove_dir_all(dir).ok();
    fs::create_dir_all(dir).unwrap();
}

#[test]
fn locked_from_the_compositor_and_from_a_locker() {
    let dir = std::env::temp_dir().join(format!("mars-core-wl-{}", std::process::id()));
    fresh_dir(&dir);
    let path = dir.join("wayland-test");
    let (notify, notifications) = mpsc::channel();
    let (seen_tx, seen) = mpsc::channel();
    let fake = fake_compositor(UnixListener::bind(&path).unwrap(), notifications, seen_tx);
    let core = Core::start_with(
        &["--modules", "session", "--observe"],
        &[("WAYLAND_DISPLAY", path.to_str().unwrap())],
    );
    let asked = seen
        .recv_timeout(Duration::from_secs(5))
        .expect("core asked the compositor");
    let ops: Vec<(u32, u16)> = asked.iter().map(|r| (r.object, r.opcode)).collect();
    assert_eq!(ops, ASKED_IN_ORDER);
    assert_eq!(word(&asked[2].args, 0), NOTIFIER_GLOBAL_NAME);
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "session")["compositor"] == "notifier"
    });
    assert_eq!(locked(&core), false);

    notify.send(LOCKED).unwrap();
    eventually(Duration::from_secs(3), || locked(&core) == true);
    notify.send(UNLOCKED).unwrap();
    eventually(Duration::from_secs(3), || locked(&core) == false);

    let mut locker = core.client(Role::Locker);
    locker
        .call("ui.shown", json!({"surfaces": ["lock"]}))
        .unwrap()
        .unwrap();
    eventually(Duration::from_secs(3), || locked(&core) == true);
    drop(locker);
    eventually(Duration::from_secs(3), || locked(&core) == false);

    acting_verbs_are_denied(&core);
    drop(core);
    drop(notify);
    fake.join().unwrap();
    fs::remove_dir_all(&dir).ok();
}

#[test]
fn each_verb_runs_its_program_and_nothing_else() {
    let bin = std::env::temp_dir().join(format!("mars-core-session-bin-{}", std::process::id()));
    fresh_dir(&bin);
    for program in [
        "loginctl",
        "mars-screen-lock",
        "mars-sleep",
        "uwsm",
        "systemctl",
        "hyprctl",
    ] {
        common::logging_script(&bin, program, "");
    }
    let core = Core::start_with(
        &["--modules", "session"],
        &[("PATH", bin.to_str().unwrap())],
    );
    let mut ui = core.client(Role::Ui);
    let verbs = [
        ("session.lock", "mars-screen-lock "),
        ("session.sleep", "mars-sleep "),
        ("session.logout", "uwsm stop"),
        ("session.reboot", "systemctl reboot"),
        (
            "session.reboot_firmware",
            "systemctl reboot --firmware-setup",
        ),
        ("session.poweroff", "systemctl poweroff"),
        ("session.hibernate", "systemctl hibernate"),
    ];
    for (done, (verb, line)) in verbs.iter().enumerate() {
        assert_eq!(
            ui.call(verb, json!({})).unwrap().unwrap(),
            json!({}),
            "{verb}"
        );
        eventually(Duration::from_secs(3), || {
            common::calls(&bin).len() == done + 1
        });
        assert_eq!(common::calls(&bin)[done], *line, "{verb}");
    }
    let wrong = ui.call("session.nothing", json!({})).unwrap().unwrap_err();
    assert_eq!(wrong.code, "unknown");
    drop(core);
    fs::remove_dir_all(bin).unwrap();
}

fn restart_refused_by(case: &str, systemctl_body: &str, verb: &str) -> (String, String) {
    let bin = std::env::temp_dir().join(format!(
        "mars-core-session-restart-{case}-{}",
        std::process::id()
    ));
    fresh_dir(&bin);
    common::logging_script(&bin, "systemctl", systemctl_body);
    let core = Core::start_with(
        &["--modules", "session"],
        &[("PATH", bin.to_str().unwrap())],
    );
    let refused = core
        .client(Role::Ui)
        .call(verb, json!({}))
        .unwrap()
        .unwrap_err();
    drop(core);
    fs::remove_dir_all(bin).unwrap();
    (refused.code, refused.msg)
}

#[test]
fn a_restart_systemctl_refuses_answers_in_its_words() {
    for (verb, said) in [
        (
            "session.reboot_firmware",
            "Cannot indicate to EFI to boot into setup mode: Operation not supported",
        ),
        ("session.reboot", "Call to Reboot failed: Access denied"),
    ] {
        let body = format!("echo '{said}' >&2\nexit 1\n");
        assert_eq!(
            restart_refused_by("said", &body, verb),
            ("failed".to_string(), said.to_string()),
            "{verb}"
        );
    }
}

#[test]
fn another_verb_answers_while_a_restart_waits_on_systemctl() {
    let bin =
        std::env::temp_dir().join(format!("mars-core-session-waiting-{}", std::process::id()));
    fresh_dir(&bin);
    common::logging_script(&bin, "systemctl", "exec /usr/bin/sleep 10\n");
    common::logging_script(&bin, "mars-screen-lock", "");
    let core = Core::start_with(
        &["--modules", "session"],
        &[("PATH", bin.to_str().unwrap())],
    );
    let mut restarting = core.client(Role::Ui);
    restarting.fire("session.reboot", json!({})).unwrap();
    eventually(Duration::from_secs(3), || {
        common::calls(&bin).contains(&"systemctl reboot".to_string())
    });

    let locked = core.client(Role::Ui).call("session.lock", json!({}));

    assert_eq!(locked.unwrap().unwrap(), json!({}));
    drop(core);
    fs::remove_dir_all(bin).unwrap();
}

#[test]
fn a_restart_refused_without_words_says_it_did_not_restart() {
    assert_eq!(
        restart_refused_by("silent", "exit 1\n", "session.reboot_firmware"),
        (
            "failed".to_string(),
            "The computer didn't restart.".to_string()
        )
    );
}
