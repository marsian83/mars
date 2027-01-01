#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]
#![expect(
    clippy::used_underscore_binding,
    reason = "zbus's interface macro passes on the fakes' arguments they ignore"
)]

pub mod common;

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use common::fprintd::{self, Reader};
use common::{Bus, BusKind, Core, LONG_WAIT, calls, eventually, logging_script, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;
use zbus::Connection;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value as ZValue};

const AGENT_PATH: &str = "/com/marslinux/Shell/PolkitAgent";
const AGENT_INTERFACE: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
const CANCELLED: &str = "org.freedesktop.PolicyKit1.Error.Cancelled";
const SESSION_ID: &str = "7";
const RIGHT_PASSWORD: &str = "right";
const PROMPT_POLL: Duration = Duration::from_millis(20);
const NO_UI_GRACE: Duration = Duration::from_secs(15);
const MESSAGE: &str = "Authentication is needed to run `/usr/bin/true' as the super user";
const PKEXEC_ACTION: &str = "org.freedesktop.policykit.exec";
const FINGERPRINT_SOCKET: &str = "run/mars/fingerprint.sock";
const ANNOUNCE: &str = "PAM_TEXT_INFO mars-fingerprint";
const PLACE: &str = "PAM_TEXT_INFO Place your right index finger on the fingerprint reader";
const NO_MATCH: &str = "PAM_ERROR_MSG Failed to match fingerprint";
const MISSED: &str = "Try again";
const PAM_STACK: &str = "etc/pam.d/polkit-1";
const MARKED_STACK: &str = "#%PAM-1.0 written by /etc/mars/fingerprint (Settings > Fingerprint)\n";
const OFFER: &str = "offer-touch";
const NOT_AT_THE_SEAT: &str = "refused: no unlocked session of yours at the seat";
const AN_OFFER_MAY_BE_TAKEN: Duration = Duration::from_secs(10);
const OFFER_STALE_WAIT: Duration = Duration::from_secs(20);
const UI_CHANGE_SEEN: Duration = Duration::from_millis(300);
const LOCK_SEEN: Duration = Duration::from_millis(300);
const ABANDONED_ENDED: &str = "the helper of an abandoned fingerprint step ended";

#[derive(Clone, Debug)]
struct Registered {
    sender: String,
    session: String,
    path: String,
}

#[derive(Default)]
struct Authority {
    registered: Arc<Mutex<Vec<Registered>>>,
}

#[zbus::interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Authority {
    #[expect(
        clippy::needless_pass_by_value,
        reason = "zbus hands a method its arguments owned"
    )]
    fn register_authentication_agent(
        &self,
        #[zbus(header)] header: zbus::message::Header<'_>,
        subject: (String, HashMap<String, OwnedValue>),
        _locale: String,
        path: String,
    ) {
        let session = String::try_from(subject.1["session-id"].try_clone().unwrap()).unwrap();
        self.registered.lock().unwrap().push(Registered {
            sender: header.sender().unwrap().to_string(),
            session: format!("{} {session}", subject.0),
            path,
        });
    }
}

struct Logind;

#[zbus::interface(name = "org.freedesktop.login1.Manager")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's methods through &self"
)]
impl Logind {
    #[zbus(name = "GetSessionByPID")]
    fn get_session_by_pid(&self, _pid: u32) -> zbus::fdo::Result<OwnedObjectPath> {
        Err(zbus::fdo::Error::Failed(
            "PID does not belong to any known session".into(),
        ))
    }

    fn get_user(&self, uid: u32) -> OwnedObjectPath {
        OwnedObjectPath::try_from(format!("/org/freedesktop/login1/user/_{uid}")).unwrap()
    }
}

struct LoginUser;

#[zbus::interface(name = "org.freedesktop.login1.User")]
#[expect(
    clippy::unused_self,
    reason = "zbus serves a fake's properties through &self"
)]
impl LoginUser {
    #[zbus(property)]
    fn display(&self) -> (String, OwnedObjectPath) {
        (
            SESSION_ID.into(),
            OwnedObjectPath::try_from("/org/freedesktop/login1/session/_37").unwrap(),
        )
    }
}

struct World {
    runtime: Runtime,
    polkitd: Connection,
    registered: Arc<Mutex<Vec<Registered>>>,
    helper_dir: PathBuf,
    sysroot: PathBuf,
    core: Core,
    bus: Bus,
}

fn uid() -> u32 {
    rustix::process::getuid().as_raw()
}

fn write_fake_helper(dir: &Path) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let body = format!(
        r#"echo $$ > {dir}/helper.pid
read cookie
echo "cookie $cookie" >> {dir}/calls
talk=$(( $(cat {dir}/talks 2>/dev/null || echo 0) + 1 ))
echo $talk > {dir}/talks
if [ -e {dir}/script-$talk ]; then
  while IFS= read -r line; do
    case "$line" in
      "until "*) until [ -e "{dir}/${{line#until }}" ]; do kill -0 $PPID 2>/dev/null || exit 0; sleep 0.02; done ;;
      SUCCESS) echo SUCCESS; exit 0 ;;
      *) echo "$line" ;;
    esac
  done < {dir}/script-$talk
else
  [ -e {dir}/asked ] || echo 'PAM_TEXT_INFO Place your finger on the reader'
  touch {dir}/asked
fi
echo 'PAM_PROMPT_ECHO_OFF Password: '
read answer || exit 0
echo "answer $answer" >> {dir}/calls
if [ "$answer" = {RIGHT_PASSWORD} ]; then echo SUCCESS; else echo FAILURE; fi
"#,
        dir = dir.display()
    );
    logging_script(dir, "helper", &body);
    dir.join("helper")
}

async fn serve_fakes(address: &str, registered: Arc<Mutex<Vec<Registered>>>) -> Connection {
    let uid = uid();
    zbus::connection::Builder::address(address)
        .unwrap()
        .name("org.freedesktop.PolicyKit1")
        .unwrap()
        .name("org.freedesktop.login1")
        .unwrap()
        .serve_at(
            "/org/freedesktop/PolicyKit1/Authority",
            Authority { registered },
        )
        .unwrap()
        .serve_at("/org/freedesktop/login1", Logind)
        .unwrap()
        .serve_at(format!("/org/freedesktop/login1/user/_{uid}"), LoginUser)
        .unwrap()
        .build()
        .await
        .unwrap()
}

impl World {
    fn start(name: &str, extra_args: &[&str]) -> World {
        let bus = Bus::start(BusKind::System);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let registered: Arc<Mutex<Vec<Registered>>> = Arc::default();
        let polkitd = runtime.block_on(serve_fakes(&bus.address, Arc::clone(&registered)));
        let helper_dir = bus.dir.join(format!("helper-{name}"));
        let helper = write_fake_helper(&helper_dir);
        let sysroot = bus.dir.join(format!("sysroot-{name}"));
        fs::create_dir_all(sysroot.join(FINGERPRINT_SOCKET).parent().unwrap()).unwrap();
        let mut args = vec!["--modules", "polkit"];
        args.extend_from_slice(extra_args);
        let core = Core::start_with(
            &args,
            &[
                ("DBUS_SYSTEM_BUS_ADDRESS", &bus.address),
                ("MARS_POLKIT_HELPER", helper.to_str().unwrap()),
                ("MARS_SYSROOT", sysroot.to_str().unwrap()),
            ],
        );
        World {
            runtime,
            polkitd,
            registered,
            helper_dir,
            sysroot,
            core,
            bus,
        }
    }

    fn agent(&self) -> Registered {
        eventually(LONG_WAIT, || !self.registered.lock().unwrap().is_empty());
        self.registered.lock().unwrap()[0].clone()
    }

    fn begin(&self, cookie: &str) -> JoinHandle<Result<(), String>> {
        self.begin_as(cookie, uid())
    }

    fn begin_as(&self, cookie: &str, user: u32) -> JoinHandle<Result<(), String>> {
        self.begin_action(cookie, user, PKEXEC_ACTION, "/usr/bin/true")
    }

    fn begin_action(
        &self,
        cookie: &str,
        user: u32,
        action: &'static str,
        command: &'static str,
    ) -> JoinHandle<Result<(), String>> {
        let agent = self.agent();
        let polkitd = self.polkitd.clone();
        let cookie = cookie.to_string();
        self.runtime.spawn(async move {
            let details = HashMap::from([("command_line", command)]);
            let identities: Vec<(&str, HashMap<&str, ZValue<'_>>)> = vec![
                ("unix-group", HashMap::from([("gid", ZValue::from(10_u32))])),
                ("unix-user", HashMap::from([("uid", ZValue::from(user))])),
            ];
            let body = (action, MESSAGE, "", details, cookie.as_str(), identities);
            polkitd
                .call_method(
                    Some(agent.sender.as_str()),
                    ObjectPath::try_from(agent.path.as_str()).unwrap(),
                    Some(AGENT_INTERFACE),
                    "BeginAuthentication",
                    &body,
                )
                .await
                .map(|_| ())
                .map_err(|error| match error {
                    zbus::Error::MethodError(name, _, _) => name.to_string(),
                    other => other.to_string(),
                })
        })
    }

    fn cancel(&self, cookie: &str) {
        let agent = self.agent();
        self.runtime
            .block_on(self.polkitd.call_method(
                Some(agent.sender.as_str()),
                ObjectPath::try_from(agent.path.as_str()).unwrap(),
                Some(AGENT_INTERFACE),
                "CancelAuthentication",
                &(cookie,),
            ))
            .unwrap();
    }

    fn verdict(&self, begun: JoinHandle<Result<(), String>>) -> Result<(), String> {
        self.runtime.block_on(begun).unwrap()
    }

    fn calls(&self) -> Vec<String> {
        calls(&self.helper_dir)
    }

    fn helper_pid(&self) -> String {
        fs::read_to_string(self.helper_dir.join("helper.pid"))
            .unwrap()
            .trim()
            .to_string()
    }

    fn prompts(&self) -> Vec<Value> {
        snap(&self.core.socket(), "prompts")
            .as_array()
            .cloned()
            .unwrap()
    }

    fn prompt_when(&self, wanted: impl Fn(&Value) -> bool) -> Value {
        self.prompt_when_within(LONG_WAIT, wanted)
    }

    fn prompt_when_within(&self, within: Duration, wanted: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + within;
        loop {
            let first = self.prompts().into_iter().next().unwrap_or(Value::Null);
            if !first.is_null() && wanted(&first) {
                return first;
            }
            assert!(
                Instant::now() < deadline,
                "the prompt stayed {first}; helper calls {:?}; core said:\n{}",
                self.calls(),
                self.core.log()
            );
            thread::sleep(PROMPT_POLL);
        }
    }

    fn asking(&self) -> Value {
        self.prompt_when(|prompt| prompt["phase"] == "asking")
    }

    fn touching(&self) -> Value {
        self.prompt_when(|prompt| prompt["phase"] == "touching")
    }

    fn script(&self, talk: u32, lines: &[&str]) {
        let script: String = lines.iter().flat_map(|line| [*line, "\n"]).collect();
        fs::write(self.helper_dir.join(format!("script-{talk}")), script).unwrap();
    }

    fn go(&self, mark: &str) {
        fs::write(self.helper_dir.join(mark), "").unwrap();
    }

    fn cookies(&self) -> Vec<String> {
        self.calls()
            .into_iter()
            .filter(|call| call.starts_with("cookie"))
            .collect()
    }

    fn serve_fingerprint_root(&self, answer: &'static str) -> Arc<Mutex<Vec<String>>> {
        self.serve_fingerprint_root_after(&[answer], None)
    }

    fn serve_fingerprint_root_after(
        &self,
        answers: &[&'static str],
        mark: Option<&str>,
    ) -> Arc<Mutex<Vec<String>>> {
        let answers = answers.to_vec();
        let listener = UnixListener::bind(self.sysroot.join(FINGERPRINT_SOCKET)).unwrap();
        let heard: Arc<Mutex<Vec<String>>> = Arc::default();
        let log = Arc::clone(&heard);
        let mark = mark.map(|mark| self.helper_dir.join(mark));
        thread::spawn(move || {
            for caller in listener.incoming() {
                let mut caller = caller.unwrap();
                let mut request = String::new();
                BufReader::new(&caller).read_line(&mut request).unwrap();
                let asked = {
                    let mut log = log.lock().unwrap();
                    log.push(request.trim_end().to_string());
                    log.len()
                };
                while mark.as_ref().is_some_and(|mark| !mark.exists()) {
                    thread::sleep(PROMPT_POLL);
                }
                let answer = answers[asked.min(answers.len()) - 1];
                writeln!(caller, "{answer}").unwrap();
            }
        });
        heard
    }

    fn switch_on(&self, answer: &'static str) -> Arc<Mutex<Vec<String>>> {
        self.switch_on_after(answer, None)
    }

    fn switch_on_after(&self, answer: &'static str, mark: Option<&str>) -> Arc<Mutex<Vec<String>>> {
        self.switch_on_answering(&[answer], mark)
    }

    fn switch_on_answering(
        &self,
        answers: &[&'static str],
        mark: Option<&str>,
    ) -> Arc<Mutex<Vec<String>>> {
        let stack = self.sysroot.join(PAM_STACK);
        fs::create_dir_all(stack.parent().unwrap()).unwrap();
        fs::write(stack, MARKED_STACK).unwrap();
        self.serve_fingerprint_root_after(answers, mark)
    }
}

fn offers(count: usize) -> Vec<String> {
    vec![OFFER.to_string(); count]
}

fn after_the_touch_step(rest: &[&'static str]) -> Vec<&'static str> {
    let mut lines = vec![ANNOUNCE, PLACE];
    lines.extend_from_slice(rest);
    lines
}

fn process_gone(pid: &str) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return true;
    };
    stat.split(") ")
        .nth(1)
        .is_some_and(|rest| rest.starts_with('Z'))
}

fn show(ui: &mut Client, surfaces: &[&str]) {
    ui.call("ui.shown", json!({"surfaces": surfaces}))
        .unwrap()
        .unwrap();
}

fn answer(ui: &mut Client, prompt: &Value, text: &str) {
    ui.call("prompt.answer", json!({"id": prompt["id"], "text": text}))
        .unwrap()
        .unwrap();
}

#[test]
fn registers_for_the_login_session_and_retries_a_wrong_password() {
    let world = World::start("retry", &[]);
    let agent = world.agent();
    assert_eq!(
        (agent.session.as_str(), agent.path.as_str()),
        ("unix-session 7", AGENT_PATH)
    );
    assert_eq!(snap(&world.core.socket(), "polkit")["agent"], "registered");
    let mut ui = world.core.client(Role::Ui);
    let begun = world.begin("cookie-1");
    let first = world.asking();
    assert_eq!(first["kind"], "auth");
    assert_eq!(first["message"], MESSAGE);
    assert_eq!(first["program"], "/usr/bin/true");
    assert_eq!(first["as_other"], Value::Null);
    assert_eq!(first["ask"], json!({"text": "Password: ", "echo": false}));
    assert_eq!(first["info"], "Place your finger on the reader");
    assert_eq!(first["failed"], 0);
    let refused = ui
        .call("prompt.answer", json!({"id": first["id"], "text": ""}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
    answer(&mut ui, &first, "wrong");
    let again = world.prompt_when(|p| p["failed"] == 1 && p["phase"] == "asking");
    assert_eq!(again["id"], first["id"]);
    assert_eq!(again["error"], "Incorrect password, try again");
    answer(&mut ui, &again, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert!(world.prompts().is_empty());
    let user = whoami();
    assert_eq!(
        world.calls(),
        [
            format!("helper {user}"),
            "cookie cookie-1".into(),
            "answer wrong".into(),
            format!("helper {user}"),
            "cookie cookie-1".into(),
            format!("answer {RIGHT_PASSWORD}"),
        ]
    );
}

#[test]
fn a_printer_request_names_the_printer_in_its_message() {
    let world = World::start("polkit-names-printer", &[]);
    let mut ui = world.core.client(Role::Ui);
    let begun = world.begin_action(
        "printer",
        uid(),
        "com.marslinux.printing.add",
        "/usr/lib/mars/root/printing add 192.168.1.50",
    );
    let prompt = world.asking();
    let message = prompt["message"].as_str().unwrap();
    assert!(message.contains("“192.168.1.50”"), "{message}");
    ui.call("prompt.cancel", json!({"id": prompt["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(world.verdict(begun), Err(CANCELLED.into()));
}

fn whoami() -> String {
    let passwd = fs::read_to_string("/etc/passwd").unwrap();
    let mine = uid().to_string();
    passwd
        .lines()
        .map(|line| line.split(':').collect::<Vec<_>>())
        .find(|fields| fields.get(2) == Some(&mine.as_str()))
        .map(|fields| fields[0].to_string())
        .unwrap()
}

#[test]
fn the_ui_cancelling_ends_the_helper_and_tells_polkitd() {
    let world = World::start("cancel", &[]);
    let mut ui = world.core.client(Role::Ui);
    let begun = world.begin("cookie-2");
    let asking = world.asking();
    let helper = world.helper_pid();
    ui.call("prompt.cancel", json!({"id": asking["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(world.verdict(begun), Err(CANCELLED.into()));
    assert!(world.prompts().is_empty());
    eventually(LONG_WAIT, || process_gone(&helper));
    assert!(!world.calls().iter().any(|call| call.starts_with("answer")));
}

#[test]
fn polkitd_cancelling_takes_the_prompt_away() {
    let world = World::start("polkitd-cancel", &[]);
    let _ui = world.core.client(Role::Ui);
    let begun = world.begin("cookie-3");
    world.asking();
    world.cancel("cookie-3");
    assert_eq!(world.verdict(begun), Err(CANCELLED.into()));
    assert!(world.prompts().is_empty());
}

#[test]
fn a_second_request_waits_for_the_first() {
    let world = World::start("queue", &[]);
    let mut ui = world.core.client(Role::Ui);
    let first = world.begin("cookie-a");
    let asking = world.asking();
    let second = world.begin("cookie-b");
    eventually(LONG_WAIT, || world.prompts().len() == 2);
    assert_eq!(world.prompts()[1]["phase"], "waiting");
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(first), Ok(()));
    let next = world.asking();
    assert_ne!(next["id"], asking["id"]);
    ui.call("prompt.cancel", json!({"id": next["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(world.verdict(second), Err(CANCELLED.into()));
    let cookies: Vec<String> = world
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("cookie"))
        .collect();
    assert_eq!(cookies, ["cookie cookie-a", "cookie cookie-b"]);
}

#[test]
fn with_no_ui_it_dismisses_before_pam_starts() {
    let world = World::start("no-ui", &[]);
    let begun = world.begin("cookie-4");
    world.prompt_when(|prompt| prompt["phase"] == "waiting");
    let verdict = world.runtime.block_on(async {
        tokio::time::timeout(NO_UI_GRACE, begun)
            .await
            .unwrap()
            .unwrap()
    });
    assert_eq!(verdict, Err(CANCELLED.into()));
    assert!(world.calls().is_empty());
    assert!(world.prompts().is_empty());
}

#[test]
fn a_ui_that_comes_back_keeps_the_conversation() {
    let world = World::start("ui-back", &[]);
    let heard = world.switch_on_after("ok", Some("offer-answers"));
    let ui_is = |here: bool| {
        eventually(LONG_WAIT, || {
            snap(&world.core.socket(), "ui.shown")["ui"] == here
        });
        thread::sleep(UI_CHANGE_SEEN);
    };
    let ui = world.core.client(Role::Ui);
    world.script(1, &[]);
    let begun = world.begin("cookie-ui-back");
    eventually(LONG_WAIT, || heard.lock().unwrap().len() == 1);
    drop(ui);
    ui_is(false);
    let mut ui = world.core.client(Role::Ui);
    ui_is(true);
    world.go("offer-answers");
    let asking = world.asking();
    thread::sleep(NO_UI_GRACE);
    assert_eq!(world.prompts(), std::slice::from_ref(&asking));
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
}

#[test]
fn an_observing_core_never_registers() {
    let world = World::start("observe", &["--observe"]);
    eventually(LONG_WAIT, || {
        snap(&world.core.socket(), "polkit")["agent"] == "observing"
    });
    assert!(world.registered.lock().unwrap().is_empty());
}

fn use_password(world: &World, ui: &mut Client, prompt: &Value) {
    ui.call("prompt.password", json!({"id": prompt["id"]}))
        .unwrap()
        .unwrap();
    world.prompt_when(|row| row["phase"] == "asking" && row["id"] == prompt["id"]);
}

#[test]
fn the_touch_step_counts_misses_then_asks_for_the_password() {
    let world = World::start("misses", &[]);
    let mut ui = world.core.client(Role::Ui);
    world.script(
        1,
        &after_the_touch_step(&[
            "until miss-1",
            NO_MATCH,
            PLACE,
            "until miss-2",
            "PAM_ERROR_MSG Remove your finger, and try touching the sensor again",
            PLACE,
            "until miss-3",
            NO_MATCH,
        ]),
    );
    let begun = world.begin("cookie-misses");
    let touching = world.touching();
    assert_eq!(touching["ask"], Value::Null);
    assert_eq!(touching["touch"], json!({"misses": 0}));
    assert_eq!(touching["info"], Value::Null);
    assert_eq!(touching["error"], Value::Null);
    let refused = ui
        .call(
            "prompt.answer",
            json!({"id": touching["id"], "text": "early"}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
    world.go("miss-1");
    let missed = world.prompt_when(|prompt| prompt["touch"]["misses"] == 1);
    assert_eq!(missed["phase"], "touching");
    assert_eq!(missed["error"], MISSED);
    world.go("miss-2");
    let missed = world.prompt_when(|prompt| prompt["touch"]["misses"] == 2);
    assert_eq!(missed["error"], MISSED);
    world.go("miss-3");
    let asking = world.asking();
    assert_eq!(asking["touch"], Value::Null);
    assert_eq!(asking["error"], Value::Null);
    assert_eq!(
        asking["info"],
        "Fingerprint didn't match. Enter your password."
    );
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert!(!world.calls().contains(&"answer early".to_string()));
}

#[test]
fn a_touch_step_that_timed_out_asks_to_continue_with_the_password() {
    let world = World::start("timeout", &[]);
    let _ui = world.core.client(Role::Ui);
    world.script(
        1,
        &after_the_touch_step(&["until timeout", "PAM_TEXT_INFO Verification timed out"]),
    );
    let begun = world.begin("cookie-timeout");
    world.touching();
    world.go("timeout");
    let asking = world.asking();
    assert_eq!(asking["info"], "Enter your password to continue");
    assert_eq!(asking["touch"], Value::Null);
    world.cancel("cookie-timeout");
    assert_eq!(world.verdict(begun), Err(CANCELLED.into()));
}

#[test]
fn a_wrong_password_after_the_touch_step_ended_opens_the_next_conversation() {
    let world = World::start("timeout-wrong", &[]);
    let heard = world.switch_on("ok");
    let mut ui = world.core.client(Role::Ui);
    world.script(
        1,
        &after_the_touch_step(&["PAM_TEXT_INFO Verification timed out"]),
    );
    world.script(2, &[]);
    let begun = world.begin("cookie-timeout-wrong");
    let asking = world.asking();
    assert_eq!(asking["info"], "Enter your password to continue");
    answer(&mut ui, &asking, "wrong");
    let again = world.prompt_when(|prompt| prompt["failed"] == 1 && prompt["phase"] == "asking");
    assert_eq!(again["error"], "Incorrect password, try again");
    answer(&mut ui, &again, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert_eq!(world.cookies().len(), 2);
    assert_eq!(*heard.lock().unwrap(), offers(2));
}

#[test]
fn a_match_approves_the_request() {
    let world = World::start("match", &[]);
    let heard = world.switch_on("ok");
    let _ui = world.core.client(Role::Ui);
    world.script(1, &after_the_touch_step(&["until touch", "SUCCESS"]));
    let begun = world.begin("cookie-match");
    world.touching();
    world.go("touch");
    assert_eq!(world.verdict(begun), Ok(()));
    assert!(world.prompts().is_empty());
    assert!(!world.calls().iter().any(|call| call.starts_with("answer")));
    assert_eq!(*heard.lock().unwrap(), offers(1));
}

#[test]
fn a_prompt_right_after_the_announce_is_a_plain_password_ask() {
    let world = World::start("busy-reader", &[]);
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &[ANNOUNCE]);
    let begun = world.begin("cookie-busy-reader");
    let asking = world.asking();
    assert_eq!(asking["info"], Value::Null);
    assert_eq!(asking["touch"], Value::Null);
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
}

#[test]
fn with_the_switch_off_the_fingerprint_socket_is_never_asked() {
    let world = World::start("switch-off", &[]);
    let (reader, _fprintd) = serve_fprintd(&world);
    let heard = world.serve_fingerprint_root("ok");
    let mut ui = world.core.client(Role::Ui);
    let begun = world.begin("cookie-switch-off");
    let asking = world.asking();
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert!(heard.lock().unwrap().is_empty());
    assert!(reader.calls().is_empty());
}

fn serve_fprintd(world: &World) -> (Arc<Reader>, Connection) {
    let reader = Reader::with_prints(&["right-index-finger"]);
    let served = fprintd::serve(&world.bus.address, Arc::clone(&reader));
    (reader, world.runtime.block_on(served))
}

#[test]
fn fprintd_is_woken_while_the_offer_is_still_unanswered() {
    let world = World::start("wake-fprintd", &[]);
    let (reader, _fprintd) = serve_fprintd(&world);
    world.switch_on_after("ok", Some("offer-answers"));
    let _ui = world.core.client(Role::Ui);
    world.script(1, &after_the_touch_step(&["SUCCESS"]));
    let begun = world.begin("cookie-wake-fprintd");
    eventually(LONG_WAIT, || reader.calls() == ["GetDefaultDevice"]);
    assert!(world.cookies().is_empty());
    world.go("offer-answers");
    assert_eq!(world.verdict(begun), Ok(()));
}

#[test]
fn an_offer_refused_falls_to_the_password() {
    let world = World::start("offer-refused", &[]);
    let heard = world.switch_on(NOT_AT_THE_SEAT);
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &[]);
    let begun = world.begin("cookie-offer-refused");
    let asking = world.asking();
    assert_eq!(asking["touch"], Value::Null);
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert_eq!(*heard.lock().unwrap(), offers(1));
    assert_eq!(world.cookies().len(), 1);
}

#[test]
fn an_offer_with_no_root_side_falls_to_the_password() {
    let world = World::start("offer-no-root", &[]);
    let stack = world.sysroot.join(PAM_STACK);
    fs::create_dir_all(stack.parent().unwrap()).unwrap();
    fs::write(stack, MARKED_STACK).unwrap();
    fs::write(world.sysroot.join(FINGERPRINT_SOCKET), "").unwrap();
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &[]);
    let begun = world.begin("cookie-offer-no-root");
    let asking = world.asking();
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert_eq!(world.cookies().len(), 1);
}

#[test]
fn use_password_starts_a_new_conversation_with_no_offer() {
    let world = World::start("use-password", &[]);
    let heard = world.switch_on("ok");
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &after_the_touch_step(&["until give-up"]));
    world.script(2, &[]);
    let begun = world.begin("cookie-use-password");
    let touching = world.touching();
    let first_helper = world.helper_pid();
    use_password(&world, &mut ui, &touching);
    let asking = world.asking();
    assert_eq!(asking["id"], touching["id"]);
    assert_eq!(asking["info"], Value::Null);
    assert_eq!(asking["touch"], Value::Null);
    assert_eq!(*heard.lock().unwrap(), offers(1));
    assert!(!process_gone(&first_helper));
    world.go("give-up");
    eventually(LONG_WAIT, || process_gone(&first_helper));
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert_eq!(
        world.cookies(),
        ["cookie cookie-use-password", "cookie cookie-use-password"]
    );
}

#[test]
fn use_password_is_only_for_a_touch_step() {
    let world = World::start("use-password-asking", &[]);
    let mut ui = world.core.client(Role::Ui);
    let begun = world.begin("cookie-plain");
    let asking = world.asking();
    let refused = ui
        .call("prompt.password", json!({"id": asking["id"]}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
    let missing = ui
        .call("prompt.password", json!({"id": "p-none"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(missing.code, "not_found");
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert_eq!(world.cookies().len(), 1);
}

#[test]
fn cancelling_a_touch_step_answers_polkitd_cancelled() {
    let world = World::start("touch-cancel", &[]);
    let heard = world.switch_on("ok");
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &after_the_touch_step(&["until never"]));
    world.script(2, &after_the_touch_step(&["until never"]));
    let by_ui = world.begin("cookie-ui-cancel");
    let touching = world.touching();
    let helper = world.helper_pid();
    ui.call("prompt.cancel", json!({"id": touching["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(world.verdict(by_ui), Err(CANCELLED.into()));
    eventually(LONG_WAIT, || process_gone(&helper));
    let by_polkitd = world.begin("cookie-polkitd-cancel");
    world.touching();
    world.cancel("cookie-polkitd-cancel");
    assert_eq!(world.verdict(by_polkitd), Err(CANCELLED.into()));
    assert!(world.prompts().is_empty());
    assert_eq!(*heard.lock().unwrap(), offers(2));
}

#[test]
fn a_wrong_password_after_use_password_asks_no_offer() {
    let world = World::start("use-password-retry", &[]);
    let heard = world.switch_on("ok");
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &after_the_touch_step(&["until never"]));
    world.script(2, &[]);
    world.script(3, &[]);
    let begun = world.begin("cookie-retry");
    let touching = world.touching();
    use_password(&world, &mut ui, &touching);
    answer(&mut ui, &world.asking(), "wrong");
    let again = world.prompt_when(|prompt| prompt["failed"] == 1 && prompt["phase"] == "asking");
    assert_eq!(again["error"], "Incorrect password, try again");
    answer(&mut ui, &again, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert_eq!(world.cookies().len(), 3);
    assert_eq!(*heard.lock().unwrap(), offers(1));
}

#[test]
fn a_request_while_locked_asks_no_offer() {
    let world = World::start("locked-request", &[]);
    let heard = world.switch_on("ok");
    let mut ui = world.core.client(Role::Ui);
    show(&mut ui, &["lock"]);
    world.script(1, &[]);
    let begun = world.begin("cookie-locked");
    let asking = world.asking();
    assert_eq!(asking["touch"], Value::Null);
    show(&mut ui, &[]);
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert_eq!(world.cookies().len(), 1);
    assert!(heard.lock().unwrap().is_empty());
}

#[test]
fn the_screen_locking_during_a_fingerprint_step_cancels_the_request() {
    let world = World::start("lock-touching", &[]);
    let _heard = world.switch_on("ok");
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &after_the_touch_step(&["until never"]));
    let begun = world.begin("cookie-lock-touching");
    world.touching();
    let helper = world.helper_pid();
    show(&mut ui, &["lock"]);
    assert_eq!(world.verdict(begun), Err(CANCELLED.into()));
    assert!(world.prompts().is_empty());
    eventually(LONG_WAIT, || process_gone(&helper));
}

#[test]
fn a_fingerprint_step_that_starts_while_locked_never_approves() {
    let world = World::start("locked-match", &[]);
    let mut ui = world.core.client(Role::Ui);
    show(&mut ui, &["lock"]);
    world.script(1, &after_the_touch_step(&["SUCCESS"]));
    let begun = world.begin("cookie-locked-match");
    assert_eq!(world.verdict(begun), Err(CANCELLED.into()));
    assert!(world.prompts().is_empty());
}

#[test]
fn locking_soon_after_use_password_cancels_the_request() {
    let world = World::start("lock-after-use-password", &[]);
    let _heard = world.switch_on("ok");
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &after_the_touch_step(&["until never"]));
    world.script(2, &[]);
    let begun = world.begin("cookie-lock-after-use-password");
    let touching = world.touching();
    use_password(&world, &mut ui, &touching);
    show(&mut ui, &["lock"]);
    assert_eq!(world.verdict(begun), Err(CANCELLED.into()));
}

#[test]
fn an_abandoned_step_counts_as_holding_the_reader_until_its_helper_ends() {
    let world = World::start("abandoned-ends", &[]);
    let _heard = world.switch_on("ok");
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &after_the_touch_step(&["until give-up"]));
    world.script(2, &[]);
    let begun = world.begin("cookie-abandoned-ends");
    let touching = world.touching();
    let first_helper = world.helper_pid();
    use_password(&world, &mut ui, &touching);
    thread::sleep(LOCK_SEEN);
    assert!(!process_gone(&first_helper));
    assert!(!world.core.log().contains(ABANDONED_ENDED));
    world.go("give-up");
    eventually(LONG_WAIT, || process_gone(&first_helper));
    eventually(LONG_WAIT, || world.core.log().contains(ABANDONED_ENDED));
    show(&mut ui, &["lock"]);
    thread::sleep(LOCK_SEEN);
    let asking = world.asking();
    assert_eq!(asking["id"], touching["id"]);
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
}

#[test]
fn an_offer_answered_after_the_lock_came_opens_a_password_ask_once_it_is_stale() {
    let world = World::start("lock-while-offering", &[]);
    let heard = world.switch_on_after("ok", Some("offer-answers"));
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &[]);
    let begun = world.begin("cookie-lock-while-offering");
    eventually(LONG_WAIT, || heard.lock().unwrap().len() == 1);
    show(&mut ui, &["lock"]);
    thread::sleep(LOCK_SEEN);
    let answered = Instant::now();
    world.go("offer-answers");
    let asking = world.prompt_when_within(OFFER_STALE_WAIT, |row| row["phase"] == "asking");
    assert!(answered.elapsed() >= AN_OFFER_MAY_BE_TAKEN);
    assert_eq!(asking["touch"], Value::Null);
    assert_eq!(world.cookies().len(), 1);
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    assert_eq!(*heard.lock().unwrap(), offers(1));
}

#[test]
fn an_offer_left_unused_by_a_cancelled_request_is_never_taken_by_the_next() {
    let world = World::start("offer-unused", &[]);
    let heard = world.switch_on_after("ok", Some("offer-answers"));
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &[]);
    let first = world.begin("cookie-offer-unused");
    eventually(LONG_WAIT, || heard.lock().unwrap().len() == 1);
    let waiting = world.prompt_when(|row| row["phase"] == "waiting");
    ui.call("prompt.cancel", json!({"id": waiting["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(world.verdict(first), Err(CANCELLED.into()));
    show(&mut ui, &["lock"]);
    thread::sleep(LOCK_SEEN);
    let second = world.begin("cookie-after-unused");
    world.prompt_when(|row| row["phase"] == "waiting");
    let answered = Instant::now();
    world.go("offer-answers");
    let asking = world.prompt_when_within(OFFER_STALE_WAIT, |row| row["phase"] == "asking");
    assert!(answered.elapsed() >= AN_OFFER_MAY_BE_TAKEN);
    assert_eq!(world.cookies(), ["cookie cookie-after-unused"]);
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(second), Ok(()));
    assert_eq!(*heard.lock().unwrap(), offers(1));
}

fn offer_left_unused(world: &World, ui: &mut Client, heard: &Arc<Mutex<Vec<String>>>) {
    let first = world.begin("cookie-left-unused");
    eventually(LONG_WAIT, || heard.lock().unwrap().len() == 1);
    let waiting = world.prompt_when(|row| row["phase"] == "waiting");
    ui.call("prompt.cancel", json!({"id": waiting["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(world.verdict(first), Err(CANCELLED.into()));
}

#[test]
fn an_offer_refused_while_an_unused_one_is_fresh_opens_once_that_is_stale() {
    let world = World::start("refused-after-unused", &[]);
    let heard = world.switch_on_answering(&["ok", NOT_AT_THE_SEAT], Some("offer-answers"));
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &[]);
    offer_left_unused(&world, &mut ui, &heard);
    let second = world.begin("cookie-refused-after-unused");
    world.prompt_when(|row| row["phase"] == "waiting");
    let answered = Instant::now();
    world.go("offer-answers");
    eventually(LONG_WAIT, || heard.lock().unwrap().len() == 2);
    let asking = world.prompt_when_within(OFFER_STALE_WAIT, |row| row["phase"] == "asking");
    assert!(answered.elapsed() >= AN_OFFER_MAY_BE_TAKEN);
    assert_eq!(asking["touch"], Value::Null);
    assert_eq!(world.cookies(), ["cookie cookie-refused-after-unused"]);
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(second), Ok(()));
    assert_eq!(*heard.lock().unwrap(), offers(2));
}

#[test]
fn a_request_for_another_user_doesnt_wait_out_an_unused_offer() {
    let world = World::start("other-user-unused", &[]);
    let heard = world.switch_on_after("ok", Some("offer-answers"));
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &[]);
    offer_left_unused(&world, &mut ui, &heard);
    let other = world.begin_as("cookie-other-user", 0);
    let waiting = world.prompt_when(|row| row["phase"] == "waiting");
    assert_eq!(waiting["as_other"], "root");
    let answered = Instant::now();
    world.go("offer-answers");
    let asking = world.prompt_when_within(AN_OFFER_MAY_BE_TAKEN, |row| row["phase"] == "asking");
    assert!(answered.elapsed() < AN_OFFER_MAY_BE_TAKEN);
    assert_eq!(world.cookies(), ["cookie cookie-other-user"]);
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(other), Ok(()));
    assert_eq!(*heard.lock().unwrap(), offers(1));
}

#[test]
fn an_abandoned_step_outliving_its_approved_request_is_left_alone_by_the_lock() {
    let world = World::start("abandoned-outlives", &[]);
    let _heard = world.switch_on("ok");
    let mut ui = world.core.client(Role::Ui);
    world.script(1, &after_the_touch_step(&["until give-up"]));
    world.script(2, &[]);
    world.script(3, &[]);
    let first = world.begin("cookie-abandoned-outlives");
    let touching = world.touching();
    let abandoned_helper = world.helper_pid();
    use_password(&world, &mut ui, &touching);
    answer(&mut ui, &world.asking(), RIGHT_PASSWORD);
    assert_eq!(world.verdict(first), Ok(()));
    assert!(!process_gone(&abandoned_helper));
    show(&mut ui, &["lock"]);
    thread::sleep(LOCK_SEEN);
    let second = world.begin("cookie-while-abandoned");
    let asking = world.asking();
    assert_eq!(asking["touch"], Value::Null);
    world.go("give-up");
    eventually(LONG_WAIT, || process_gone(&abandoned_helper));
    eventually(LONG_WAIT, || world.core.log().contains(ABANDONED_ENDED));
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(second), Ok(()));
    assert!(world.prompts().is_empty());
    assert!(!world.core.log().contains("panicked"));
}

fn missed_then_cancelled(world: &World, ui: &mut Client, talk: u32, misses: usize) {
    let mut lines = after_the_touch_step(&[]);
    lines.extend(std::iter::repeat_n(NO_MATCH, misses));
    world.script(talk, &lines);
    let begun = world.begin(&format!("cookie-misses-{talk}"));
    let asking = world.asking();
    ui.call("prompt.cancel", json!({"id": asking["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(world.verdict(begun), Err(CANCELLED.into()));
}

#[test]
fn ten_misses_across_prompts_ask_no_offer_until_one_is_approved() {
    let world = World::start("misses-across", &[]);
    let heard = world.switch_on("ok");
    let mut ui = world.core.client(Role::Ui);
    missed_then_cancelled(&world, &mut ui, 1, 5);
    missed_then_cancelled(&world, &mut ui, 2, 5);
    assert_eq!(*heard.lock().unwrap(), offers(2));
    world.script(3, &[]);
    let begun = world.begin("cookie-password-only");
    let asking = world.asking();
    assert_eq!(*heard.lock().unwrap(), offers(2));
    answer(&mut ui, &asking, RIGHT_PASSWORD);
    assert_eq!(world.verdict(begun), Ok(()));
    world.script(4, &after_the_touch_step(&["until never"]));
    let begun = world.begin("cookie-reader-again");
    let touching = world.touching();
    assert_eq!(*heard.lock().unwrap(), offers(3));
    ui.call("prompt.cancel", json!({"id": touching["id"]}))
        .unwrap()
        .unwrap();
    assert_eq!(world.verdict(begun), Err(CANCELLED.into()));
}
