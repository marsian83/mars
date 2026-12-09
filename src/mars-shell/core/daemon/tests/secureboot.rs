#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Write;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use common::{Core, LONG_WAIT, eventually, remove_dir_if_present, until};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use serde_json::{Value, json};

const TOPIC: &str = "secureboot";
const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
const SETTLE: Duration = Duration::from_millis(600);

struct Helper {
    enrolled: &'static str,
    finished: bool,
    heard: Vec<String>,
    held: Vec<&'static str>,
}

impl Helper {
    fn answer(&self, request: &str) -> String {
        match request {
            "status" => {
                let machine = json!({
                    "image": true,
                    "enrolled": self.enrolled,
                    "other_os": false,
                    "sbctl": true,
                    "finished": self.enrolled != "no" && self.finished,
                });
                format!("ok {machine}")
            }
            "enroll" => "ok".to_string(),
            _ => "refused: not a secure boot request".to_string(),
        }
    }

    fn holds(&mut self, request: &str) -> bool {
        let Some(at) = self.held.iter().position(|held| *held == request) else {
            return false;
        };
        self.held.remove(at);
        true
    }

    fn heard(&self, request: &str) -> usize {
        self.heard.iter().filter(|heard| *heard == request).count()
    }
}

struct Machine {
    root: PathBuf,
    helper: Arc<Mutex<Helper>>,
    release: Sender<()>,
    released: Arc<Mutex<Receiver<()>>>,
}

impl Machine {
    fn new(case: &str) -> Machine {
        let root = env::temp_dir().join(format!("mars-core-secureboot-{case}-{}", process::id()));
        remove_dir_if_present(&root);
        fs::create_dir_all(root.join("run/mars")).unwrap();
        let (release, released) = mpsc::channel();
        Machine {
            root,
            helper: Arc::new(Mutex::new(Helper {
                enrolled: "no",
                finished: true,
                heard: Vec::new(),
                held: Vec::new(),
            })),
            release,
            released: Arc::new(Mutex::new(released)),
        }
    }

    fn in_setup_mode(self) -> Machine {
        self.efivar("SecureBoot", &[6, 0, 0, 0, 0]);
        self.efivar("SetupMode", &[6, 0, 0, 0, 1]);
        self.efivar(
            "OsIndicationsSupported",
            &[6, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0],
        );
        self
    }

    fn efivar(&self, name: &str, bytes: &[u8]) {
        let efivars = self.root.join("sys/firmware/efi/efivars");
        fs::create_dir_all(&efivars).unwrap();
        fs::write(efivars.join(format!("{name}-{GLOBAL}")), bytes).unwrap();
    }

    fn with_unreadable_firmware(self) -> Machine {
        let efivars = self.root.join("sys/firmware/efi/efivars");
        fs::create_dir_all(efivars.join(format!("SecureBoot-{GLOBAL}"))).unwrap();
        self
    }

    fn firmware_readable_again(self) -> Machine {
        let efivars = self.root.join("sys/firmware/efi/efivars");
        fs::remove_dir(efivars.join(format!("SecureBoot-{GLOBAL}"))).unwrap();
        self.in_setup_mode()
    }

    fn leaves_setup_mode(&self) {
        self.efivar("SetupMode", &[6, 0, 0, 0, 0]);
    }

    fn with_helper(self) -> Machine {
        let listener = UnixListener::bind(self.root.join("run/mars/secureboot.sock")).unwrap();
        let helper = Arc::clone(&self.helper);
        let released = Arc::clone(&self.released);
        thread::spawn(move || {
            for caller in listener.incoming() {
                let helper = Arc::clone(&helper);
                let released = Arc::clone(&released);
                thread::spawn(move || {
                    let mut caller = caller.unwrap();
                    let mut request = String::new();
                    BufReader::new(&caller).read_line(&mut request).unwrap();
                    let request = request.trim_end();
                    let (answer, held) = {
                        let mut helper = helper.lock().unwrap();
                        helper.heard.push(request.to_string());
                        (helper.answer(request), helper.holds(request))
                    };
                    if held {
                        released.lock().unwrap().recv().unwrap();
                    }
                    writeln!(caller, "{answer}").ok();
                });
            }
        });
        self
    }

    fn hold_next(&self, request: &'static str) {
        self.helper.lock().unwrap().held.push(request);
    }

    fn release(&self) {
        self.release.send(()).unwrap();
    }

    fn heard(&self, request: &str) -> usize {
        self.helper.lock().unwrap().heard(request)
    }

    fn core(&self) -> Core {
        Core::start_with(
            &["--modules", "secureboot"],
            &[("MARS_SYSROOT", self.root.to_str().unwrap())],
        )
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        remove_dir_if_present(&self.root);
    }
}

struct Follower {
    client: Client,
    mirror: Mirror,
}

impl Follower {
    fn of(core: &Core) -> Follower {
        let mut client = core.client(Role::Ctl);
        client.sub(&[TOPIC]).unwrap().unwrap();
        Follower {
            client,
            mirror: Mirror::new(),
        }
    }

    fn states_until(&mut self, wanted: impl Fn(&Value) -> bool) -> Vec<Value> {
        let mut seen = Vec::new();
        loop {
            if let Some(state) = self.mirror.get(TOPIC) {
                seen.push(state.clone());
                if wanted(state) {
                    return seen;
                }
            }
            let msg = until(&mut self.client, LONG_WAIT, |_| true);
            self.mirror.apply(&msg).ok();
        }
    }

    fn state_when(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        self.states_until(wanted).pop().unwrap()
    }
}

fn is_read(state: &Value) -> bool {
    state["read"] == true
}

fn is_enrolling(state: &Value) -> bool {
    state["enrolling"] == true
}

fn enroll_in_the_background(core: &Core) -> thread::JoinHandle<Result<Value, String>> {
    let mut caller = core.client(Role::Ctl);
    thread::spawn(move || {
        caller
            .call("secureboot.enroll", json!({}))
            .unwrap()
            .map_err(|refused| refused.code)
    })
}

#[test]
fn the_state_and_what_the_firmware_offers_are_published_once_followed() {
    let machine = Machine::new("read").in_setup_mode().with_helper();
    let core = machine.core();

    let state = Follower::of(&core).state_when(is_read);

    assert_eq!(state["applies"], true);
    assert_eq!(state["state"], "setup_mode");
    assert_eq!(state["firmware_setup"], true);
    assert_eq!(machine.heard("status"), 1);
}

#[test]
fn turning_on_while_turning_on_is_busy() {
    let machine = Machine::new("busy").in_setup_mode().with_helper();
    machine.hold_next("enroll");
    let core = machine.core();
    let mut follower = Follower::of(&core);
    follower.state_when(is_read);

    let first = enroll_in_the_background(&core);
    follower.state_when(is_enrolling);
    let refused = core
        .client(Role::Ctl)
        .call("secureboot.enroll", json!({}))
        .unwrap()
        .unwrap_err();
    machine.release();

    assert_eq!(refused.code, "busy");
    assert_eq!(first.join().unwrap(), Ok(json!({})));
    assert_eq!(machine.heard("enroll"), 1);
}

#[test]
fn a_follow_or_a_read_while_turning_on_waits_for_its_own_read() {
    let machine = Machine::new("wait").in_setup_mode().with_helper();
    machine.hold_next("enroll");
    let core = machine.core();
    let mut first = Follower::of(&core);
    first.state_when(is_read);
    drop(first);

    let enrolling = enroll_in_the_background(&core);
    eventually(LONG_WAIT, || machine.heard("enroll") == 1);
    let mut follower = Follower::of(&core);
    follower.state_when(is_enrolling);
    core.client(Role::Ctl)
        .call("secureboot.read", json!({}))
        .unwrap()
        .unwrap();
    thread::sleep(SETTLE);
    let statuses_while_turning_on = machine.heard("status");
    machine.helper.lock().unwrap().enrolled = "this_boot";
    machine.release();
    enrolling.join().unwrap().unwrap();
    let after = follower.state_when(|state| state["state"] == "pending");
    thread::sleep(SETTLE);

    assert_eq!(statuses_while_turning_on, 1);
    assert_eq!(after["enrolling"], false);
    assert_eq!(machine.heard("status"), 2);
}

#[test]
fn a_read_running_when_turning_on_starts_is_dropped() {
    let machine = Machine::new("dropped").in_setup_mode().with_helper();
    let core = machine.core();
    let mut follower = Follower::of(&core);
    follower.state_when(is_read);

    machine.hold_next("status");
    core.client(Role::Ctl)
        .call("secureboot.read", json!({}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || machine.heard("status") == 2);
    machine.helper.lock().unwrap().enrolled = "this_boot";
    core.client(Role::Ctl)
        .call("secureboot.enroll", json!({}))
        .unwrap()
        .unwrap();
    follower.state_when(|state| state["state"] == "pending" && !is_enrolling(state));
    machine.release();
    thread::sleep(SETTLE);
    machine.leaves_setup_mode();
    machine.helper.lock().unwrap().enrolled = "earlier";
    core.client(Role::Ctl)
        .call("secureboot.read", json!({}))
        .unwrap()
        .unwrap();
    let seen = follower.states_until(|state| state["state"] == "switch_off");

    assert!(
        seen.iter().all(|state| state["state"] != "setup_mode"),
        "{seen:?}"
    );
}

#[test]
fn turning_on_without_secure_boot_is_unavailable_and_asks_nothing() {
    let machine = Machine::new("bios").with_helper();
    let core = machine.core();

    let refused = core
        .client(Role::Ctl)
        .call("secureboot.enroll", json!({}))
        .unwrap()
        .unwrap_err();

    assert_eq!(refused.code, "unavailable");
    assert_eq!(machine.heard("enroll"), 0);
}

#[test]
fn a_firmware_unreadable_at_start_is_a_failed_read_until_read_again() {
    let machine = Machine::new("unknown")
        .with_unreadable_firmware()
        .with_helper();
    let core = machine.core();
    let mut follower = Follower::of(&core);
    let failed = follower.state_when(is_read);
    assert_eq!(failed["applies"], false);
    assert!(
        failed["unavailable"]
            .as_str()
            .is_some_and(|why| why.contains("SecureBoot")),
        "{failed}"
    );

    let _machine = machine.firmware_readable_again();
    core.client(Role::Ctl)
        .call("secureboot.read", json!({}))
        .unwrap()
        .unwrap();
    let state = follower.state_when(|state| state["applies"] == true);

    assert_eq!(state["state"], "setup_mode");
    assert_eq!(state["unavailable"], Value::Null);
    assert_eq!(state["firmware_setup"], true);
}

#[test]
fn turning_on_with_a_firmware_unread_since_start_reads_it_first() {
    let machine = Machine::new("unknown-enroll")
        .with_unreadable_firmware()
        .with_helper();
    let core = machine.core();
    let failed = Follower::of(&core).state_when(is_read);
    assert_ne!(failed["unavailable"], Value::Null);
    let machine = machine.firmware_readable_again();

    let turned_on = core
        .client(Role::Ctl)
        .call("secureboot.enroll", json!({}))
        .unwrap();

    assert_eq!(turned_on.unwrap(), json!({}));
    assert_eq!(machine.heard("enroll"), 1);
}

#[test]
fn keys_in_with_a_boot_file_unsigned_are_unfinished_from_the_status_alone() {
    let machine = Machine::new("unfinished").in_setup_mode().with_helper();
    machine.leaves_setup_mode();
    {
        let mut helper = machine.helper.lock().unwrap();
        helper.enrolled = "earlier";
        helper.finished = false;
    }
    let core = machine.core();

    let state = Follower::of(&core).state_when(is_read);

    assert_eq!(state["state"], "switch_off");
    assert_eq!(state["unfinished"], true);
    assert_eq!(state["message"], Value::Null);
    assert_eq!(state["sbctl"], true);
}
