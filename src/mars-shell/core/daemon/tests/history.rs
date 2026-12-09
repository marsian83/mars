#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use common::{Core, LONG_WAIT, calls, logging_script, remove_dir_if_present, until};
use mars_core_proto::Role;
use mars_core_proto::client::{CallError, Client};
use mars_core_proto::mirror::Mirror;
use serde_json::{Value, json};

const TOPIC: &str = "history";
const POLICY: &str = r#"<policyconfig><action id="com.marslinux.undo.undo-to"/></policyconfig>"#;
const UNDO_TO_12: &str = "pkexec /usr/lib/mars-undo/mars-undo undo-to 12";
const CANCEL: &str = "systemctl start --no-ask-password mars-undo-cancel.service";

fn history(points: &[Value]) -> String {
    json!({"updated": 1_577_934_245, "points": points, "undoing": null}).to_string()
}

fn point(n: u64, kind: &str, changes: &[&str]) -> Value {
    json!({"n": n, "when": 1_577_872_800, "kind": kind, "changes": changes,
           "kernel": "6.1.0-test"})
}

struct Machine {
    root: PathBuf,
}

impl Machine {
    fn new(case: &str) -> Machine {
        let root = env::temp_dir().join(format!("mars-core-history-{}-{case}", process::id()));
        remove_dir_if_present(&root);
        let machine = Machine { root };
        for dir in [
            "bin",
            "var/lib/mars-boot",
            "var/lib/pacman",
            "run",
            "data",
            "home",
        ] {
            fs::create_dir_all(machine.root.join(dir)).unwrap();
        }
        machine.write(
            "usr/share/polkit-1/actions/com.marslinux.undo.policy",
            POLICY,
        );
        machine.write(
            "var/lib/mars-boot/history.json",
            &history(&[
                point(12, "update", &["mesa\t24.3.0-1", "glibc\t2.40-1"]),
                point(13, "remove", &["-gimp"]),
            ]),
        );
        machine.pkexec_answers(0, "");
        logging_script(&machine.bin(), "systemctl", "exit 0");
        machine
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn bin(&self) -> PathBuf {
        self.root.join("bin")
    }

    fn pkexec_answers(&self, exit: i32, says: &str) {
        logging_script(
            &self.bin(),
            "pkexec",
            &format!("printf '%s\\n' '{says}' >&2; exit {exit}"),
        );
    }

    fn core(&self, observing: bool) -> Core {
        let mut args = vec!["--modules", "history"];
        if observing {
            args.push("--observe");
        }
        let path = format!("{}:/usr/bin", self.bin().display());
        let data = self.root.join("data");
        let home = self.root.join("home");
        Core::start_with(
            &args,
            &[
                ("MARS_SYSROOT", self.root.to_str().unwrap()),
                ("PATH", &path),
                ("XDG_DATA_HOME", data.to_str().unwrap()),
                ("XDG_DATA_DIRS", data.to_str().unwrap()),
                ("HOME", home.to_str().unwrap()),
            ],
        )
    }

    fn calls(&self) -> Vec<String> {
        calls(&self.bin())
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

    fn state_when(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        loop {
            let current = self.mirror.get(TOPIC);
            if let Some(state) = current.filter(|&state| wanted(state)) {
                return state.clone();
            }
            let msg = until(&mut self.client, LONG_WAIT, |_| true);
            self.mirror.apply(&msg).ok();
        }
    }
}

fn has_points(count: usize) -> impl Fn(&Value) -> bool {
    move |state| {
        state["points"]
            .as_array()
            .is_some_and(|points| points.len() == count)
    }
}

fn called(core: &Core, verb: &str, args: Value) -> Result<Value, CallError> {
    core.client(Role::Ctl).call(verb, args).unwrap()
}

#[test]
fn a_follower_sees_the_points_newest_first() {
    let machine = Machine::new("follow");
    let core = machine.core(false);

    let state = Follower::of(&core).state_when(has_points(2));

    assert_eq!(state["updated"], 1_577_934_245);
    assert_eq!(state["blocked"], Value::Null);
    assert_eq!(state["points"][0]["n"], 13);
    assert_eq!(state["points"][0]["kind"], "remove");
    assert_eq!(state["points"][0]["undoes"], 1);
    assert_eq!(state["points"][1]["undoes"], 2);
    assert_eq!(
        state["points"][1]["changes_summary"],
        "2 changes: mesa and glibc"
    );
}

#[test]
fn a_new_history_and_a_running_pacman_reach_a_follower() {
    let machine = Machine::new("watch");
    let core = machine.core(false);
    let mut follower = Follower::of(&core);
    follower.state_when(has_points(2));

    machine.write(
        "var/lib/mars-boot/history.json",
        &history(&[point(14, "install", &["steam\t-"])]),
    );
    let state = follower.state_when(has_points(1));
    assert_eq!(state["points"][0]["changes_summary"], "steam");

    machine.write("var/lib/pacman/db.lck", "");
    follower.state_when(|state| state["blocked"] == "busy");
    fs::remove_file(machine.root.join("var/lib/pacman/db.lck")).unwrap();
    follower.state_when(|state| state["blocked"].is_null());
}

#[test]
fn undoing_asks_for_a_password_for_mars_undo() {
    let machine = Machine::new("undo");
    let core = machine.core(false);

    assert_eq!(
        called(&core, "history.undo_to", json!({"n": 12})).unwrap(),
        json!({})
    );
    assert_eq!(machine.calls(), [UNDO_TO_12]);
}

#[test]
fn a_refusal_comes_back_as_its_line() {
    let machine = Machine::new("refused");
    machine.pkexec_answers(3, "mars-undo: an update is being tried: restart first");
    let core = machine.core(false);

    let refused = called(&core, "history.undo_to", json!({"n": 12})).unwrap_err();

    assert_eq!(refused.code, "refused");
    assert_eq!(refused.msg, "an update is being tried: restart first");
}

#[test]
fn a_dismissed_password_cancels() {
    let machine = Machine::new("dismissed");
    machine.pkexec_answers(
        126,
        "Error executing command as another user: Not authorized",
    );
    let core = machine.core(false);

    let refused = called(&core, "history.undo_to", json!({"n": 12})).unwrap_err();

    assert_eq!(refused.code, "canceled");
}

#[test]
fn only_a_plain_number_is_sent_to_root() {
    let machine = Machine::new("number");
    let core = machine.core(false);

    for wrong in [json!({"n": "12; reboot"}), json!({"n": -12}), json!({})] {
        let refused = called(&core, "history.undo_to", wrong).unwrap_err();
        assert_eq!(refused.code, "bad_request");
    }
    assert!(machine.calls().is_empty());
}

#[test]
fn dont_undo_starts_the_cancel_unit() {
    let machine = Machine::new("cancel");
    let core = machine.core(false);

    assert_eq!(
        called(&core, "history.cancel", json!({})).unwrap(),
        json!({})
    );
    assert_eq!(machine.calls(), [CANCEL]);
}

#[test]
fn an_observing_core_neither_undoes_nor_cancels() {
    let machine = Machine::new("observe");
    let core = machine.core(true);

    for verb in ["history.undo_to", "history.cancel"] {
        let refused = called(&core, verb, json!({"n": 12})).unwrap_err();
        assert_eq!(refused.code, "denied");
    }
    assert!(machine.calls().is_empty());
}
