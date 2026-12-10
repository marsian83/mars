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
use std::path::{Path, PathBuf};
use std::process;
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;

use common::{Core, LONG_WAIT, remove_dir_if_present, until};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use serde_json::{Value, json};

const TOPIC: &str = "prompts";
const KIND: &str = "group.added";
const DOCKER_AT: i64 = 1_765_290_000;

#[derive(Default)]
struct Helper {
    refusal: Option<&'static str>,
    heard: Vec<String>,
}

struct Machine {
    root: PathBuf,
    pending: PathBuf,
    helper: Arc<Mutex<Helper>>,
}

fn write_whole(path: &Path, text: &str) {
    let temp = path.with_file_name(".pending.new");
    fs::write(&temp, text).unwrap();
    fs::rename(&temp, path).unwrap();
}

fn waiting(changes: &[(&str, i64)]) -> String {
    let rows: Vec<Value> = changes
        .iter()
        .map(|(group, at)| json!({"group": group, "at": at}))
        .collect();
    Value::from(rows).to_string()
}

impl Machine {
    fn new(case: &str) -> Machine {
        let machine = Machine::before_the_first_scan(case);
        fs::create_dir_all(machine.pending.parent().unwrap()).unwrap();
        machine
    }

    fn before_the_first_scan(case: &str) -> Machine {
        let root = env::temp_dir().join(format!("mars-core-tripwire-{case}-{}", process::id()));
        remove_dir_if_present(&root);
        let uid = rustix::process::getuid().as_raw();
        fs::create_dir_all(root.join("run/mars")).unwrap();
        Machine {
            pending: root.join(format!("var/lib/mars-tripwire/users/{uid}/pending")),
            root,
            helper: Arc::default(),
        }
    }

    fn waiting(self, changes: &[(&str, i64)]) -> Machine {
        write_whole(&self.pending, &waiting(changes));
        self
    }

    fn with_helper(self) -> Machine {
        let listener = UnixListener::bind(self.root.join("run/mars/tripwire.sock")).unwrap();
        let helper = Arc::clone(&self.helper);
        let pending = self.pending.clone();
        thread::spawn(move || {
            for caller in listener.incoming() {
                let mut caller = caller.unwrap();
                let mut request = String::new();
                BufReader::new(&caller).read_line(&mut request).unwrap();
                let answer = answered(&helper, &pending, request.trim_end());
                writeln!(caller, "{answer}").unwrap();
            }
        });
        self
    }

    fn core(&self, extra: &[&str]) -> Core {
        let mut args = vec!["--modules", "tripwire"];
        args.extend_from_slice(extra);
        Core::start_with(&args, &[("MARS_SYSROOT", self.root.to_str().unwrap())])
    }

    fn heard(&self) -> Vec<String> {
        self.helper.lock().unwrap().heard.clone()
    }
}

fn answered(helper: &Mutex<Helper>, pending: &Path, request: &str) -> String {
    let mut helper = helper.lock().unwrap();
    helper.heard.push(request.to_string());
    if let Some(refusal) = helper.refusal {
        return refusal.to_string();
    }
    let (word, group) = request.split_once(' ').unwrap();
    let left: Vec<Value> =
        serde_json::from_str::<Vec<Value>>(&fs::read_to_string(pending).unwrap())
            .unwrap()
            .into_iter()
            .filter(|change| change["group"] != group)
            .collect();
    write_whole(pending, &Value::from(left).to_string());
    match word {
        "confirm" => "ok confirmed".to_string(),
        _ => "ok removed".to_string(),
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        remove_dir_if_present(&self.root);
    }
}

struct Prompts {
    client: Client,
    mirror: Mirror,
}

impl Prompts {
    fn of(core: &Core) -> Prompts {
        let mut client = core.client(Role::Ctl);
        client.sub(&[TOPIC]).unwrap().unwrap();
        Prompts {
            client,
            mirror: Mirror::new(),
        }
    }

    fn rows_when(&mut self, wanted: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        loop {
            if let Some(Value::Array(rows)) = self.mirror.get(TOPIC) {
                let ours: Vec<Value> = rows
                    .iter()
                    .filter(|row| row["kind"] == KIND)
                    .cloned()
                    .collect();
                if wanted(&ours) {
                    return ours;
                }
            }
            let msg = until(&mut self.client, LONG_WAIT, |_| true);
            self.mirror.apply(&msg).ok();
        }
    }

    fn row_when(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        self.rows_when(|rows| rows.iter().any(&wanted))
            .into_iter()
            .find(|row| wanted(row))
            .unwrap()
    }
}

fn answer(
    core: &Core,
    id: &Value,
    choice: &str,
) -> Result<Value, mars_core_proto::client::CallError> {
    core.client(Role::Ui)
        .call("prompt.answer", json!({"id": id, "choice": choice}))
        .unwrap()
}

#[test]
fn a_change_waiting_at_start_is_asked_in_cores_words() {
    let machine = Machine::new("start").waiting(&[("docker", DOCKER_AT)]);
    let core = machine.core(&[]);

    let row = Prompts::of(&core).row_when(|row| row["group"] == "docker");

    assert_eq!(row["phase"], "asking");
    assert_eq!(row["title"], "Your account was added to “docker”");
    assert_eq!(row["grave"], true);
    assert_eq!(row["at"], DOCKER_AT * 1000);
    assert_eq!(row["note"], Value::Null);
    assert_eq!(row["error"], Value::Null);
}

#[test]
fn a_change_written_later_is_asked_and_one_taken_back_goes() {
    let machine = Machine::new("later");
    let core = machine.core(&[]);
    let mut prompts = Prompts::of(&core);

    write_whole(
        &machine.pending,
        &waiting(&[("docker", DOCKER_AT), ("input", DOCKER_AT + 5)]),
    );
    let rows = prompts.rows_when(|rows| rows.len() == 2);
    assert_eq!(rows[0]["group"], "docker");
    assert_eq!(rows[1]["group"], "input");
    assert_eq!(
        rows[1]["meaning"],
        "Reads every key you type, passwords included, and can type into any window"
    );

    write_whole(&machine.pending, &waiting(&[("input", DOCKER_AT + 5)]));
    let rows = prompts.rows_when(|rows| rows.len() == 1);
    assert_eq!(rows[0]["group"], "input");
}

#[test]
fn a_change_written_before_the_state_folder_existed_is_still_asked() {
    let machine = Machine::before_the_first_scan("no-folder");
    let core = machine.core(&[]);
    let mut prompts = Prompts::of(&core);

    fs::create_dir_all(machine.pending.parent().unwrap()).unwrap();
    write_whole(&machine.pending, &waiting(&[("docker", DOCKER_AT)]));

    prompts.row_when(|row| row["group"] == "docker");
}

#[test]
fn confirm_tells_the_root_side_and_the_answered_row_stays_until_put_away() {
    let machine = Machine::new("confirm")
        .waiting(&[("docker", DOCKER_AT)])
        .with_helper();
    let core = machine.core(&[]);
    let mut prompts = Prompts::of(&core);
    let row = prompts.row_when(|row| row["group"] == "docker");

    answer(&core, &row["id"], "confirm").unwrap();

    assert_eq!(machine.heard(), ["confirm docker"]);
    let confirmed = prompts.row_when(|row| row["phase"] == "confirmed");
    assert_eq!(
        confirmed["note"],
        "Confirmed. Your account keeps this access."
    );
    core.client(Role::Ui)
        .call("prompt.cancel", json!({"id": row["id"]}))
        .unwrap()
        .unwrap();
    prompts.rows_when(<[Value]>::is_empty);
}

#[test]
fn undo_tells_the_root_side_and_says_only_what_is_certain() {
    let machine = Machine::new("undo")
        .waiting(&[("docker", DOCKER_AT)])
        .with_helper();
    let core = machine.core(&[]);
    let mut prompts = Prompts::of(&core);
    let row = prompts.row_when(|row| row["group"] == "docker");

    answer(&core, &row["id"], "undo").unwrap();

    assert_eq!(machine.heard(), ["undo docker"]);
    let removed = prompts.row_when(|row| row["phase"] == "removed");
    assert_eq!(
        removed["note"],
        "Removed. Anything already started with it keeps it until you log out."
    );
}

#[test]
fn a_refusal_from_the_root_side_asks_again_in_cores_words() {
    let machine = Machine::new("refused")
        .waiting(&[("docker", DOCKER_AT)])
        .with_helper();
    machine.helper.lock().unwrap().refusal = Some("refused not-pending");
    let core = machine.core(&[]);
    let mut prompts = Prompts::of(&core);
    let row = prompts.row_when(|row| row["group"] == "docker");

    let refused = answer(&core, &row["id"], "undo").unwrap_err();

    assert_eq!(refused.code, "failed");
    assert_eq!(refused.msg, "This change isn't waiting any more.");
    let again = prompts.row_when(|row| row["error"] != Value::Null);
    assert_eq!(again["phase"], "failed");
    assert_eq!(again["error"], "This change isn't waiting any more.");
}

#[test]
fn the_root_sides_own_words_never_reach_the_person() {
    let machine = Machine::new("worded")
        .waiting(&[("docker", DOCKER_AT)])
        .with_helper();
    let core = machine.core(&[]);
    let row = Prompts::of(&core).row_when(|row| row["group"] == "docker");

    for (said, shown) in [
        (
            "failed undo",
            "Your account couldn't be taken out of “docker”. Try again.",
        ),
        ("refused not-a-person", "The system refused the answer."),
        ("refused not-a-request", "The system refused the answer."),
        (
            "refused not-set-up",
            "This can't be answered yet: run setup.sh.",
        ),
        (
            "gpasswd: cannot lock /etc/group",
            "The system's answer couldn't be read. Try again.",
        ),
        (
            "ok confirmed",
            "The system's answer couldn't be read. Try again.",
        ),
    ] {
        machine.helper.lock().unwrap().refusal = Some(said);
        let refused = answer(&core, &row["id"], "undo").unwrap_err();
        assert_eq!(refused.msg, shown, "{said}");
    }
}

#[test]
fn an_unanswered_row_cannot_be_put_away_and_only_confirm_or_undo_answer() {
    let machine = Machine::new("cancel")
        .waiting(&[("docker", DOCKER_AT)])
        .with_helper();
    let core = machine.core(&[]);
    let row = Prompts::of(&core).row_when(|row| row["group"] == "docker");
    let mut ui = core.client(Role::Ui);

    let refused = ui
        .call("prompt.cancel", json!({"id": row["id"]}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
    assert_eq!(refused.msg, "Answer it first: Confirm or Undo.");
    let unknown = answer(&core, &row["id"], "keep").unwrap_err();
    assert_eq!(unknown.code, "bad_request");
    assert!(machine.heard().is_empty());
    assert_eq!(
        Prompts::of(&core).rows_when(|rows| !rows.is_empty()).len(),
        1
    );
}

#[test]
fn an_observing_core_asks_nothing_it_could_not_take_an_answer_to() {
    let machine = Machine::new("observe")
        .waiting(&[("docker", DOCKER_AT)])
        .with_helper();
    let core = machine.core(&["--observe"]);

    let refused = answer(&core, &json!("p1"), "undo").unwrap_err();

    assert_eq!(refused.code, "not_found");
    assert!(Prompts::of(&core).rows_when(|_| true).is_empty());
    assert!(machine.heard().is_empty());
}

#[test]
fn with_no_root_side_the_answer_says_to_run_setup() {
    let machine = Machine::new("unset").waiting(&[("docker", DOCKER_AT)]);
    let core = machine.core(&[]);
    let row = Prompts::of(&core).row_when(|row| row["group"] == "docker");

    let refused = answer(&core, &row["id"], "confirm").unwrap_err();

    assert_eq!(refused.code, "unavailable");
    assert_eq!(refused.msg, "This can't be answered yet: run setup.sh.");
}

#[test]
fn a_row_the_root_side_couldnt_take_can_wait_until_the_list_changes() {
    let machine = Machine::new("set-aside").waiting(&[("docker", DOCKER_AT), ("input", DOCKER_AT)]);
    let core = machine.core(&[]);
    let mut prompts = Prompts::of(&core);
    let rows = prompts.rows_when(|rows| rows.len() == 2);

    for row in &rows {
        answer(&core, &row["id"], "undo").unwrap_err();
    }
    prompts.rows_when(|rows| rows.iter().all(|row| row["phase"] == "failed"));
    for row in &rows {
        core.client(Role::Ui)
            .call("prompt.cancel", json!({"id": row["id"]}))
            .unwrap()
            .unwrap();
    }
    prompts.rows_when(<[Value]>::is_empty);

    write_whole(
        &machine.pending,
        &waiting(&[
            ("docker", DOCKER_AT),
            ("input", DOCKER_AT),
            ("video", DOCKER_AT),
        ]),
    );
    assert_eq!(prompts.rows_when(|rows| rows.len() == 3).len(), 3);
}

#[test]
fn a_failed_row_can_wait_after_another_row_was_answered() {
    let machine = Machine::new("one-failed")
        .waiting(&[("docker", DOCKER_AT), ("input", DOCKER_AT)])
        .with_helper();
    let core = machine.core(&[]);
    let mut prompts = Prompts::of(&core);
    let rows = prompts.rows_when(|rows| rows.len() == 2);

    machine.helper.lock().unwrap().refusal = Some("failed undo");
    answer(&core, &rows[0]["id"], "undo").unwrap_err();
    machine.helper.lock().unwrap().refusal = None;
    answer(&core, &rows[1]["id"], "confirm").unwrap();
    prompts.row_when(|row| row["phase"] == "confirmed");

    core.client(Role::Ui)
        .call("prompt.cancel", json!({"id": rows[0]["id"]}))
        .unwrap()
        .unwrap();
    let left = prompts.rows_when(|rows| rows.len() == 1);
    assert_eq!(left[0]["group"], "input");
}
