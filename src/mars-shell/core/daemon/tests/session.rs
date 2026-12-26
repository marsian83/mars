#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::path::Path;
use std::time::Duration;

use common::Core;
use common::eventually;
use common::snap;
use common::wayland::Compositor;
use common::wayland::DISPLAY;
use common::wayland::FIRST_BOUND;
use common::wayland::REGISTRY;
use common::wayland::word;
use mars_core_proto::Role;
use serde_json::json;

const NOTIFIER: u32 = FIRST_BOUND;
const NOTIFICATION: u32 = NOTIFIER + 1;

const NOTIFIER_GLOBAL_NAME: u32 = 12;
const LOCKED: u16 = 0;
const UNLOCKED: u16 = 1;

const ASKED_IN_ORDER: [(u32, u16); 5] = [
    (DISPLAY, 1),
    (DISPLAY, 0),
    (REGISTRY, 0),
    (NOTIFIER, 1),
    (DISPLAY, 0),
];
const GLOBALS: [(u32, &str, u32); 2] = [
    (9, "wl_seat", 7),
    (NOTIFIER_GLOBAL_NAME, "hyprland_lock_notifier_v1", 1),
];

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
    let compositor = Compositor::serve(&path, &GLOBALS, 3);
    let core = Core::start_with(
        &["--modules", "session", "--observe"],
        &[("WAYLAND_DISPLAY", path.to_str().unwrap())],
    );
    let asked = compositor
        .asked
        .recv_timeout(Duration::from_secs(5))
        .expect("core asked the compositor");
    let ops: Vec<(u32, u16)> = asked.iter().map(|r| (r.object, r.opcode)).collect();
    assert_eq!(ops, ASKED_IN_ORDER);
    assert_eq!(word(&asked[2].args, 0), NOTIFIER_GLOBAL_NAME);
    eventually(Duration::from_secs(3), || {
        snap(&core.socket(), "session")["compositor"] == "notifier"
    });
    assert_eq!(locked(&core), false);

    compositor.send(NOTIFICATION, LOCKED);
    eventually(Duration::from_secs(3), || locked(&core) == true);
    compositor.send(NOTIFICATION, UNLOCKED);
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
    compositor.stop();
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
