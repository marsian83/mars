#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use common::{Core, LONG_WAIT, calls, eventually, logging_script, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::{Value, json};

const TOPIC: &str = "github.account";
const LOGIN: &str = "gh auth login --hostname github.com --git-protocol https --web --skip-ssh-key";
const SET_UP_GIT: &str = "gh auth setup-git --hostname github.com";
const APPROVED: &str = "approved";
const RUNS_OUT: &str = "runs-out";
const LINGERS: &str = "lingers";
const SIGNED_IN: &str = "signed-in";
const LOGIN_PID: &str = "login-pid";
const SLOW_SETUP: &str = "slow-setup";

static NEXT_ACCOUNT: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gh {
    Installed,
    Missing,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Acting,
    Observing,
}

fn scratch() -> PathBuf {
    let number = NEXT_ACCOUNT.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("mars-core-github-{}-{number}", std::process::id()));
    fs::remove_dir_all(&dir).ok();
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn fake_gh(bin: &Path) {
    let dir = bin.display();
    logging_script(
        bin,
        "gh",
        &format!(
            r#"case "$1 $2" in
"config get")
    if [ -e {dir}/{SIGNED_IN} ]; then
        echo alice
    else
        echo 'could not find key "user"' >&2
        exit 1
    fi ;;
"auth login")
    echo $$ > {dir}/{LOGIN_PID}
    echo '! One-time code (ABCD-1234) copied to clipboard' >&2
    echo 'Open this URL to continue in your web browser: https://github.com/login/device' >&2
    if [ -e {dir}/{RUNS_OUT} ]; then
        echo 'failed to authenticate via web browser: authentication timed out' >&2
        exit 1
    fi
    while [ ! -e {dir}/{APPROVED} ]; do /usr/bin/sleep 0.05; done
    : > {dir}/{SIGNED_IN}
    while [ -e {dir}/{LINGERS} ]; do /usr/bin/sleep 0.05; done ;;
"auth setup-git")
    while [ -e {dir}/{SLOW_SETUP} ]; do /usr/bin/sleep 0.05; done ;;
esac
"#
        ),
    );
}

struct Fake {
    bin: PathBuf,
}

impl Fake {
    fn new(gh: Gh) -> Fake {
        let bin = scratch();
        if gh == Gh::Installed {
            fake_gh(&bin);
        }
        Fake { bin }
    }

    fn mark(&self, name: &str) {
        fs::write(self.bin.join(name), "").unwrap();
    }

    fn unmark(&self, name: &str) {
        fs::remove_file(self.bin.join(name)).unwrap();
    }

    fn start(self, profile: Profile) -> Account {
        let mut args = vec!["--modules", "github"];
        if profile == Profile::Observing {
            args.extend(["--profile", "dev"]);
        }
        let core = Core::start_with(&args, &[("PATH", self.bin.to_str().unwrap())]);
        Account {
            core,
            fake: self,
            follower: None,
        }
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.bin).ok();
    }
}

struct Account {
    core: Core,
    fake: Fake,
    follower: Option<Client>,
}

impl Account {
    fn start(gh: Gh, profile: Profile) -> Account {
        let mut account = Fake::new(gh).start(profile);
        account.follow();
        account
    }

    fn follow(&mut self) {
        let mut follower = self.core.client(Role::Ctl);
        follower.sub(&[TOPIC]).unwrap().unwrap();
        self.follower = Some(follower);
    }

    fn stop_following(&mut self) {
        drop(self.follower.take());
    }

    fn bin(&self) -> &Path {
        &self.fake.bin
    }

    fn topic(&self) -> Value {
        snap(&self.core.socket(), TOPIC)
    }

    fn call(&self, verb: &str) -> Result<Value, String> {
        let mut ui = self.core.client(Role::Ui);
        ui.call(verb, json!({}))
            .unwrap()
            .map_err(|error| format!("{}: {}", error.code, error.msg))
    }

    fn sign_in_until_the_code_shows(&self) {
        self.call("github.sign_in").unwrap();
        eventually(LONG_WAIT, || {
            self.topic()["signing_in"]
                == json!({"code": "ABCD-1234", "url": "https://github.com/login/device",
                          "copied": true})
        });
    }

    fn login_running(&self) -> bool {
        let pid = fs::read_to_string(self.bin().join(LOGIN_PID)).unwrap();
        Path::new("/proc").join(pid.trim()).exists()
    }

    fn made(&self, call: &str) -> bool {
        self.times_made(call) > 0
    }

    fn times_made(&self, call: &str) -> usize {
        calls(self.bin())
            .iter()
            .filter(|made| *made == call)
            .count()
    }

    fn finishing(&self) -> bool {
        self.topic()["signing_in"] == json!({"finishing": true})
    }
}

fn signed_out() -> Value {
    json!({"installed": true, "signed_in": false})
}

fn signed_in() -> Value {
    json!({"installed": true, "signed_in": true, "login": "alice"})
}

#[test]
fn the_first_state_is_read_without_anyone_following() {
    let fake = Fake::new(Gh::Installed);
    fake.mark(SIGNED_IN);
    let account = fake.start(Profile::Acting);
    assert_eq!(account.topic(), signed_in());
}

#[test]
fn signing_in_shows_the_code_then_the_login_once_approved() {
    let account = Account::start(Gh::Installed, Profile::Acting);
    eventually(LONG_WAIT, || account.topic() == signed_out());
    account.sign_in_until_the_code_shows();
    assert_eq!(account.topic()["signed_in"], false);
    account.fake.mark(APPROVED);
    eventually(LONG_WAIT, || account.topic() == signed_in());
    assert!(account.made(LOGIN), "{:?}", calls(account.bin()));
    assert!(account.made(SET_UP_GIT), "{:?}", calls(account.bin()));
}

#[test]
fn stopping_a_sign_in_ends_gh_without_a_failure() {
    let account = Account::start(Gh::Installed, Profile::Acting);
    account.sign_in_until_the_code_shows();
    account.call("github.sign_in_stop").unwrap();
    eventually(LONG_WAIT, || account.topic() == signed_out());
    eventually(LONG_WAIT, || !account.login_running());
    assert!(!account.made(SET_UP_GIT), "{:?}", calls(account.bin()));
}

#[test]
fn a_stop_right_after_approval_still_ends_signed_in() {
    let account = Account::start(Gh::Installed, Profile::Acting);
    account.fake.mark(LINGERS);
    account.sign_in_until_the_code_shows();
    account.fake.mark(APPROVED);
    eventually(LONG_WAIT, || account.bin().join(SIGNED_IN).exists());
    account.call("github.sign_in_stop").unwrap();
    eventually(LONG_WAIT, || account.topic() == signed_in());
    assert!(account.made(SET_UP_GIT), "{:?}", calls(account.bin()));
    assert!(!account.login_running());
}

#[test]
fn a_stop_while_finishing_changes_nothing() {
    let account = Account::start(Gh::Installed, Profile::Acting);
    account.fake.mark(SLOW_SETUP);
    account.sign_in_until_the_code_shows();
    account.fake.mark(APPROVED);
    eventually(LONG_WAIT, || account.finishing());
    account.call("github.sign_in_stop").unwrap();
    assert!(account.finishing());
    account.fake.unmark(SLOW_SETUP);
    eventually(LONG_WAIT, || account.topic() == signed_in());
    assert!(account.made(SET_UP_GIT), "{:?}", calls(account.bin()));
}

#[test]
fn signing_in_while_a_stop_settles_is_busy_and_ends_signed_in() {
    let account = Account::start(Gh::Installed, Profile::Acting);
    account.fake.mark(LINGERS);
    account.fake.mark(SLOW_SETUP);
    account.sign_in_until_the_code_shows();
    account.fake.mark(APPROVED);
    eventually(LONG_WAIT, || account.bin().join(SIGNED_IN).exists());
    account.call("github.sign_in_stop").unwrap();
    assert!(account.finishing());
    let refused = account.call("github.sign_in").unwrap_err();
    assert!(refused.starts_with("busy"), "{refused}");
    account.fake.unmark(SLOW_SETUP);
    eventually(LONG_WAIT, || account.topic() == signed_in());
    assert_eq!(account.times_made(LOGIN), 1, "{:?}", calls(account.bin()));
}

#[test]
fn losing_every_follower_stops_the_sign_in() {
    let mut account = Account::start(Gh::Installed, Profile::Acting);
    account.sign_in_until_the_code_shows();
    account.stop_following();
    eventually(LONG_WAIT, || !account.login_running());
    eventually(LONG_WAIT, || account.topic() == signed_out());
}

#[test]
fn a_second_sign_in_while_one_runs_is_busy() {
    let account = Account::start(Gh::Installed, Profile::Acting);
    account.sign_in_until_the_code_shows();
    let refused = account.call("github.sign_in").unwrap_err();
    assert!(refused.starts_with("busy"), "{refused}");
}

#[test]
fn a_code_that_runs_out_says_so() {
    let account = Account::start(Gh::Installed, Profile::Acting);
    account.fake.mark(RUNS_OUT);
    account.call("github.sign_in").unwrap();
    eventually(LONG_WAIT, || {
        account.topic()
            == json!({"installed": true, "signed_in": false,
                      "failed": "The code ran out. Try again."})
    });
}

#[test]
fn an_observing_core_refuses_to_sign_in() {
    let account = Account::start(Gh::Installed, Profile::Observing);
    eventually(LONG_WAIT, || account.topic() == signed_out());
    let refused = account.call("github.sign_in").unwrap_err();
    assert!(refused.starts_with("denied"), "{refused}");
    assert!(!account.made(LOGIN), "{:?}", calls(account.bin()));
}

#[test]
fn without_gh_there_is_nothing_to_sign_in_to() {
    let account = Account::start(Gh::Missing, Profile::Acting);
    assert_eq!(
        account.topic(),
        json!({"installed": false, "signed_in": false})
    );
    let refused = account.call("github.sign_in").unwrap_err();
    assert!(refused.starts_with("unavailable"), "{refused}");
}
