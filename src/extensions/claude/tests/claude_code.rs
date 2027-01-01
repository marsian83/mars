#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Child;
use std::process::Command;
use std::process::Stdio;
use std::time::Duration;

use common::FakeCore;
use common::served;
use mars_ext_claude::Places;
use serde_json::Value;
use serde_json::json;

const SETTLED: Duration = Duration::from_millis(600);
const LOGIN_ASKED_AGAIN: Duration = Duration::from_secs(1);
const USAGE: &str = r#"{"type":"control_response","response":{"response":{"rate_limits":{"limits":[{"group":"weekly","percent":80,"resets_at":"2126-12-31T13:00:00+00:00","scope":null}]}}}}"#;

struct Machine {
    root: PathBuf,
    places: Places,
}

impl Machine {
    fn new(name: &str) -> Machine {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", process::id()));
        fs::remove_dir_all(&root).ok();
        for folder in ["claude/sessions", "state", "run", "bin", "units", "home"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let machine = Machine {
            places: Places {
                claude_config: root.join("claude"),
                claude_json: root.join("claude.json"),
                home: root.join("home"),
                state: root.join("state"),
                remote_folders: root.join("remote-folders.json"),
                runtime: root.join("run"),
                data_dirs: Vec::new(),
                program_dirs: vec![root.join("bin")],
            },
            root,
        };
        machine.signed_in(true);
        machine.claude_knows(true, &[]);
        machine.program(
            "claude",
            r#"if [ "$1" = auth ]; then cat ROOT/login; else cat >/dev/null; cat ROOT/usage; fi"#,
        );
        machine.program(
            "systemctl",
            r#"case $2 in
show)
  for unit in ROOT/units/*; do
    [ -e "$unit" ] || continue
    printf 'Id=%s\nActiveState=%s\n\n' "${unit##*/}" "$(cat "$unit")"
  done
  ;;
stop)
  rm -f "ROOT/units/$3"
  echo "stop $3" >>ROOT/log
  ;;
restart)
  echo active >"ROOT/units/$3"
  echo "restart $3" >>ROOT/log
  ;;
esac"#,
        );
        machine.program(
            "systemd-run",
            r#"case "$*" in *" readlink "*)
  while [ "$1" != -- ]; do shift; done
  shift
  exec "$@"
  ;;
esac
for word; do
  case $word in --unit=*) echo active >"ROOT/units/${word#--unit=}" ;; esac
done
echo "start $*" >>ROOT/log"#,
        );
        fs::write(machine.root.join("usage"), USAGE).unwrap();
        machine
    }

    fn program(&self, name: &str, body: &str) {
        let path = self.root.join("bin").join(name);
        let body = body.replace("ROOT", self.root.to_str().unwrap());
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn signed_in(&self, signed_in: bool) {
        let login = json!({"loggedIn": signed_in, "authMethod": "claude.ai"});
        fs::write(self.root.join("login"), login.to_string()).unwrap();
    }

    fn claude_knows(&self, allowed: bool, trusted: &[&Path]) {
        let projects: serde_json::Map<String, Value> = trusted
            .iter()
            .map(|folder| {
                let trust = json!({"hasTrustDialogAccepted": true});
                (folder.to_str().unwrap().to_string(), trust)
            })
            .collect();
        let file = json!({"remoteDialogSeen": allowed, "projects": projects});
        fs::write(&self.places.claude_json, file.to_string()).unwrap();
    }

    fn folder(&self, name: &str) -> PathBuf {
        let folder = self.root.join("home").join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn session_in(&self, folder: &Path) -> Child {
        let child = Command::new("sleep").arg("60").spawn().unwrap();
        let file = json!({"pid": child.id(), "sessionId": format!("s-{}", child.id()),
            "cwd": folder, "kind": "interactive", "entrypoint": "cli", "status": "busy"});
        let path = self.places.claude_config.join("sessions");
        fs::write(path.join(format!("{}.json", child.id())), file.to_string()).unwrap();
        child
    }

    fn saved_chat(&self, id: &str, cwd: &Path, lines: &[Value]) {
        let named: String = (cwd.to_str().unwrap().chars())
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let project = self.places.claude_config.join("projects").join(named);
        fs::create_dir_all(&project).unwrap();
        let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
        fs::write(project.join(format!("{id}.jsonl")), lines.join("\n")).unwrap();
    }

    fn log(&self) -> String {
        fs::read_to_string(self.root.join("log")).unwrap_or_default()
    }

    fn units(&self) -> usize {
        fs::read_dir(self.root.join("units")).unwrap().count()
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn server_by_hand_in(folder: &Path) -> Child {
    fs::write(folder.join("rc"), "read -r line\n").unwrap();
    Command::new("sh")
        .arg0("claude")
        .arg("rc")
        .current_dir(folder)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap()
}

async fn chats_told(core: &mut FakeCore, folder: &Path) -> Vec<(String, String)> {
    let title = folder.file_name().unwrap().to_str().unwrap();
    core.until("the folder is listed", |core| {
        !folder_row(core, title).is_null()
    })
    .await;
    let asked = json!({"folder": folder});
    let answer = core.call("remote_chats", asked).await.unwrap();
    let words = |chat: &Value, key: &str| chat[key].as_str().unwrap().to_string();
    (answer["chats"].as_array().unwrap().iter())
        .map(|chat| (words(chat, "id"), words(chat, "title")))
        .collect()
}

fn folder_row<'core>(core: &'core FakeCore, title: &str) -> &'core Value {
    core.published("remote_control")
        .and_then(|topic| topic["folders"].as_array())
        .and_then(|folders| folders.iter().find(|row| row["title"] == title))
        .unwrap_or(&Value::Null)
}

fn said(cwd: &Path, entrypoint: &str, origin: &Value, day: u32, words: &str) -> Value {
    json!({"type": "user", "cwd": cwd, "entrypoint": entrypoint, "origin": origin,
        "timestamp": format!("2025-03-{day:02}T12:00:00.000Z"),
        "message": {"role": "user", "content": [{"type": "text", "text": words}]}})
}

fn says(core: &FakeCore, title: &str, sub: &str) -> bool {
    folder_row(core, title)["sub"] == sub
}

#[tokio::test]
async fn a_folder_claude_runs_in_is_served_until_switched_off() {
    let machine = Machine::new("served");
    let site = machine.folder("site");
    machine.claude_knows(true, &[&site]);
    let mut session = machine.session_in(&site);
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.shown(&["ext.claude.panel"]).await;
        core.until("the server is ready", |core| says(core, "site", "Ready"))
            .await;
        let started = machine.log();
        assert_eq!(started.matches("start ").count(), 1, "{started}");
        assert!(started.contains("PartOf=mars-ext@claude.socket"));
        assert!(started.contains("--no-create-session-in-dir"));

        let off = json!({"folder": site, "on": false});
        core.call("remote_switch", off).await.unwrap();
        core.until("it is off", |core| says(core, "site", "Off"))
            .await;
        core.heard_for(SETTLED).await;
        assert_eq!(machine.units(), 0, "its server stopped and stayed so");

        let unknown = json!({"folder": "/etc", "on": true});
        let refused = core.call("remote_switch", unknown).await;
        assert_eq!(refused.unwrap_err(), "bad_request");
    })
    .await;
    session.kill().unwrap();
    session.wait().unwrap();
}

#[tokio::test]
async fn a_server_you_run_yourself_is_left_to_it_until_it_ends() {
    let machine = Machine::new("by-hand");
    let garden = machine.folder("garden");
    machine.claude_knows(true, &[&garden]);
    let mut session = machine.session_in(&garden);
    let mut yours = server_by_hand_in(&garden);
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.until("it says so", |core| {
            says(core, "garden", "Running in a terminal")
        })
        .await;
        core.heard_for(SETTLED).await;
        assert_eq!(machine.units(), 0, "no second server beside it");

        yours.kill().unwrap();
        yours.wait().unwrap();
        core.shown(&["ext.claude.panel"]).await;
        core.until("the folder has one again", |core| {
            says(core, "garden", "Ready")
        })
        .await;
        assert_eq!(machine.units(), 1);
    })
    .await;
    session.kill().unwrap();
    session.wait().unwrap();
}

#[tokio::test]
async fn asking_for_the_usage_is_no_session_of_yours() {
    let machine = Machine::new("asking");
    let own = machine.places.state.clone();
    machine.claude_knows(true, &[&own]);
    let mut asking = machine.session_in(&own);
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.heard_for(SETTLED).await;
        assert_eq!(core.published("sessions"), Some(&json!([])));
        assert_eq!(machine.units(), 0);
    })
    .await;
    asking.kill().unwrap();
    asking.wait().unwrap();
}

#[tokio::test]
async fn a_folder_nobody_trusted_waits_for_you() {
    let machine = Machine::new("untrusted");
    let recipes = machine.folder("recipes");
    let mut session = machine.session_in(&recipes);
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.until("it says so", |core| {
            says(core, "recipes", "Not trusted yet")
        })
        .await;
        core.heard_for(SETTLED).await;
        assert_eq!(machine.units(), 0);
        core.call("remote_trust", json!({"folder": recipes}))
            .await
            .unwrap();
        let opened = core.asked_for("spawn.cmd");
        assert_eq!(opened[0]["argv"], json!(["claude"]));
        assert_eq!(opened[0]["folder"], json!(recipes));

        machine.claude_knows(true, &[&recipes]);
        core.shown(&["ext.claude.panel"]).await;
        core.until("it is served once trusted", |core| {
            says(core, "recipes", "Ready")
        })
        .await;
    })
    .await;
    session.kill().unwrap();
    session.wait().unwrap();
}

#[tokio::test]
async fn signed_out_pauses_folders_until_the_sign_in_returns() {
    let machine = Machine::new("signin");
    machine.signed_in(false);
    let site = machine.folder("site");
    machine.claude_knows(true, &[&site]);
    let mut session = machine.session_in(&site);
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.until("it pauses", |core| {
            says(core, "site", "Paused")
                && core.published("remote_control").unwrap()["notice"]["call"] == "sign_in"
        })
        .await;
        assert_eq!(core.published("usage").unwrap()["signed_out"], true);

        machine.signed_in(true);
        fs::write(machine.places.claude_config.join(".credentials.json"), "{}").unwrap();
        core.until("the usage reaches the bar", |core| {
            core.published("usage")
                .is_some_and(|usage| usage["bar"] == "80%")
        })
        .await;
        core.heard_for(SETTLED).await;
        assert_eq!(machine.units(), 1);
    })
    .await;
    session.kill().unwrap();
    session.wait().unwrap();
}

#[tokio::test]
async fn a_sign_in_is_noticed_after_claudes_folder_was_deleted_and_made_again() {
    let machine = Machine::new("signin-new-folder");
    machine.signed_in(false);
    let config = &machine.places.claude_config;
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.until("it is signed out", |core| {
            usage_says(core, "Sign in to see it")
        })
        .await;
        fs::remove_dir_all(config).unwrap();
        fs::create_dir_all(config.join("sessions")).unwrap();
        core.heard_for(LOGIN_ASKED_AGAIN).await;
        assert!(usage_says(&core, "Sign in to see it"));

        machine.signed_in(true);
        fs::write(config.join(".credentials.json"), "{}").unwrap();
        core.until("the usage is known", |core| {
            usage_says(core, "Weekly limit, 80% used")
        })
        .await;
    })
    .await;
}

fn usage_says(core: &FakeCore, sub: &str) -> bool {
    core.published("usage")
        .is_some_and(|usage| usage["sub"] == sub)
}

#[tokio::test]
async fn a_sign_in_that_gives_no_answer_counts_as_signed_in() {
    let machine = Machine::new("no-sign-in-answer");
    fs::write(machine.root.join("login"), "").unwrap();
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.until("the usage is known", |core| {
            usage_says(core, "Weekly limit, 80% used")
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn a_usage_question_that_failed_says_so_until_the_panel_asks_again() {
    let machine = Machine::new("no-usage");
    fs::write(machine.root.join("usage"), "").unwrap();
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.until("it says so", |core| usage_says(core, "Couldn't check"))
            .await;
        fs::write(machine.root.join("usage"), USAGE).unwrap();
        core.shown(&["ext.claude.panel"]).await;
        core.until("the usage is known", |core| {
            usage_says(core, "Weekly limit, 80% used")
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn the_usage_is_asked_for_once_the_internet_is_back() {
    let machine = Machine::new("back-online");
    fs::write(machine.root.join("usage"), "").unwrap();
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.until("it couldn't check", |core| {
            usage_says(core, "Couldn't check")
        })
        .await;
        core.topic("internet", json!({"online": false})).await;
        core.until("it waits", |core| usage_says(core, "Waiting for internet"))
            .await;
        fs::write(machine.root.join("usage"), USAGE).unwrap();
        core.topic("internet", json!({"online": true})).await;
        core.until("the usage is known", |core| {
            usage_says(core, "Weekly limit, 80% used")
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn a_limits_reset_is_told_in_the_clock_people_chose() {
    let machine = Machine::new("hours");
    let reset_has_a_half_of_day = |core: &FakeCore| {
        core.published("usage")?["limits"][0]["resets"]
            .as_str()
            .map(|resets| resets.ends_with('M'))
    };
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.until("it counts to 24", |core| {
            reset_has_a_half_of_day(core) == Some(false)
        })
        .await;
        core.topic("region", json!({"hours24": false})).await;
        core.until("it counts to 12", |core| {
            reset_has_a_half_of_day(core) == Some(true)
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn servers_outlive_the_extension_and_start_again_after_a_boot() {
    let machine = Machine::new("boot");
    let site = machine.folder("site");
    machine.claude_knows(true, &[&site]);
    let mut session = machine.session_in(&site);
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.heard_for(SETTLED).await;
        assert_eq!(machine.units(), 1);
    })
    .await;
    session.kill().unwrap();
    session.wait().unwrap();
    assert_eq!(machine.units(), 1, "the server goes on without it");

    fs::remove_dir_all(machine.root.join("units")).unwrap();
    fs::create_dir_all(machine.root.join("units")).unwrap();
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.heard_for(SETTLED).await;
        assert_eq!(machine.units(), 1, "started with no session open");
    })
    .await;
}

#[tokio::test]
async fn without_claude_code_nothing_is_offered() {
    let mut machine = Machine::new("absent");
    machine.places.program_dirs = vec![env::temp_dir().join("no-programs-here")];
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        core.until("it says so", |core| {
            core.published("remote_control")
                .is_some_and(|topic| topic["installed"] == false)
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn a_folder_tells_its_chats_from_the_app_latest_first() {
    let machine = Machine::new("chats");
    let site = machine.folder("site");
    let garden = machine.folder("garden");
    let old_way_in = machine.root.join("home/old-site");
    symlink(&site, &old_way_in).unwrap();
    let person = json!({"kind": "human"});
    let by_app = |cwd: &Path, day, words: &str| said(cwd, "sdk-cli", &person, day, words);

    let title = json!({"type": "ai-title", "aiTitle": "Plant the beds"});
    let first = by_app(&site, 3, "What grows here?");
    machine.saved_chat(
        "titled",
        &site,
        &[first, by_app(&site, 9, "And now?"), title],
    );
    machine.saved_chat(
        "untitled",
        &site,
        &[by_app(&site, 5, "Paint it red\nplease")],
    );
    machine.saved_chat(
        "moved",
        &old_way_in,
        &[by_app(&old_way_in, 7, "Before the move")],
    );
    machine.saved_chat("elsewhere", &garden, &[by_app(&garden, 8, "Not here")]);
    let scripted = said(&site, "sdk-cli", &Value::Null, 8, "A script's run");
    machine.saved_chat("scripted", &site, &[scripted]);
    let in_editor = said(&site, "claude-vscode", &person, 8, "In the editor");
    machine.saved_chat("editor", &site, &[in_editor]);
    machine.saved_chat("empty", &site, &[]);

    let mut session = machine.session_in(&site);
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        let latest_first = [
            ("titled", "Plant the beds"),
            ("moved", "Before the move"),
            ("untitled", "Paint it red"),
        ];
        let latest_first = latest_first.map(|(id, title)| (id.to_string(), title.to_string()));
        assert_eq!(chats_told(&mut core, &site).await, latest_first);
    })
    .await;
    session.kill().unwrap();
    session.wait().unwrap();
}

#[tokio::test]
async fn a_saved_chat_goes_on_in_a_terminal() {
    let machine = Machine::new("resumed");
    let site = machine.folder("site");
    let mut session = machine.session_in(&site);
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        chats_told(&mut core, &site).await;
        let resumed = json!({"folder": site, "id": "titled"});
        core.call("remote_resume", resumed).await.unwrap();
        let opened = core.asked_for("spawn.cmd");
        assert_eq!(opened[0]["argv"], json!(["claude", "--resume", "titled"]));
        assert_eq!(opened[0]["folder"], json!(site));

        let an_option = json!({"folder": site, "id": "--help"});
        let refused = core.call("remote_resume", an_option).await;
        assert_eq!(refused.unwrap_err(), "bad_request");
        let unlisted = core.call("remote_chats", json!({"folder": "/etc"})).await;
        assert_eq!(unlisted.unwrap_err(), "bad_request");
    })
    .await;
    session.kill().unwrap();
    session.wait().unwrap();
}

#[tokio::test]
async fn only_the_ten_latest_chats_are_told() {
    let machine = Machine::new("many");
    let site = machine.folder("site");
    let person = json!({"kind": "human"});
    for day in 1..=14 {
        let line = said(&site, "sdk-cli", &person, day, &format!("Day {day}"));
        machine.saved_chat(&format!("day-{day}"), &site, &[line]);
    }
    let mut session = machine.session_in(&site);
    served(&machine.places, async |mut core| {
        core.connected(json!([])).await;
        let told = chats_told(&mut core, &site).await;
        let titles: Vec<String> = told.into_iter().map(|(_, title)| title).collect();
        let latest: Vec<String> = (5..=14).rev().map(|day| format!("Day {day}")).collect();
        assert_eq!(titles, latest);
    })
    .await;
    session.kill().unwrap();
    session.wait().unwrap();
}
