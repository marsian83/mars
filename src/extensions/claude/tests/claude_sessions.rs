#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Child;
use std::process::Command;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use common::FakeCore;
use mars_ext_claude::Places;
use serde_json::Value;
use serde_json::json;
use tokio::net::UnixStream;

const FINISHED_WITHIN: Duration = Duration::from_secs(1);
const GONE_WITHIN: Duration = Duration::from_millis(500);
const UNSHOWN_STEP_WAIT: Duration = Duration::from_millis(800);
const HOOK_ANSWERED_WITHIN: Duration = Duration::from_millis(200);

fn places(name: &str) -> Places {
    let dir = env::temp_dir().join(format!("mars-ext-claude-{name}-{}", process::id()));
    fs::remove_dir_all(&dir).ok();
    let places = Places {
        claude_config: dir.join("claude"),
        claude_json: dir.join("claude.json"),
        remote_folders: dir.join("remote-folders.json"),
        home: PathBuf::from("/home/someone"),
        state: dir.join("state"),
        runtime: dir.join("run"),
        data_dirs: Vec::new(),
        program_dirs: Vec::new(),
    };
    fs::create_dir_all(places.claude_config.join("sessions")).unwrap();
    fs::create_dir_all(&places.runtime).unwrap();
    places
}

async fn served<F: Future<Output = ()>>(places: &Places, script: impl FnOnce(FakeCore) -> F) {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let (core, events) = mars_ext::connect(ours);
    let ((), served) = tokio::join!(
        script(FakeCore::on(theirs)),
        mars_ext_claude::serve(core, events, places)
    );
    served.unwrap();
}

fn proc_start(pid: u32) -> String {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    stat.rsplit_once(')')
        .unwrap()
        .1
        .split_whitespace()
        .nth(19)
        .unwrap()
        .to_string()
}

fn now_ms() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(since.as_millis()).unwrap()
}

fn sleeper() -> Child {
    Command::new("sleep").arg("60").spawn().unwrap()
}

struct ClaudeSession {
    sessions: PathBuf,
    pid: u32,
}

impl ClaudeSession {
    fn write(&self, status: &str, at: i64) {
        let file = json!({"pid": self.pid, "sessionId": "s-1", "cwd": "/home/someone/proj.x",
            "startedAt": 1_700_000_000_000_i64, "procStart": proc_start(self.pid),
            "kind": "interactive", "entrypoint": "cli", "status": status, "statusUpdatedAt": at});
        let partial = self.sessions.join(".tmp");
        fs::write(&partial, file.to_string()).unwrap();
        fs::rename(&partial, self.sessions.join(format!("{}.json", self.pid))).unwrap();
    }
}

fn unlisted_sessions(sessions: &Path) {
    fs::write(
        sessions.join("1.json"),
        json!({"pid": 1, "sessionId": "init", "kind": "sdk"}).to_string(),
    )
    .unwrap();
    let stale = json!({"pid": process::id(), "sessionId": "old", "procStart": "1",
        "status": "idle"});
    fs::write(
        sessions.join(format!("{}.json", process::id())),
        stale.to_string(),
    )
    .unwrap();
}

fn transcript_with_title_and_a_step(config: &Path) {
    let projects = config.join("projects/-home-someone-proj-x");
    fs::create_dir_all(&projects).unwrap();
    let lines = [
        json!({"type": "ai-title", "aiTitle": "Fix the flaky test"}),
        json!({"type": "last-prompt", "lastPrompt": "please fix\nthe test"}),
        json!({"type": "user", "message": {"content": "please fix the test"}}),
        json!({"type": "assistant", "message": {"content": [{"type": "tool_use",
            "name": "Bash", "input": {"command": "cargo test"}}]}}),
    ];
    let text: Vec<String> = lines.iter().map(ToString::to_string).collect();
    fs::write(projects.join("s-1.jsonl"), format!("{}\n", text.join("\n"))).unwrap();
}

fn rows(core: &FakeCore) -> usize {
    core.rows().len()
}

fn summary(core: &FakeCore) -> &Value {
    core.published("summary").unwrap_or(&Value::Null)
}

#[tokio::test]
async fn sessions_follow_files_and_processes() {
    let places = places("sessions");
    let sessions = places.claude_config.join("sessions");
    let mut child = sleeper();
    let session = ClaudeSession {
        sessions: sessions.clone(),
        pid: child.id(),
    };
    let started_ms = now_ms();
    session.write("busy", started_ms);
    unlisted_sessions(&sessions);
    transcript_with_title_and_a_step(&places.claude_config);
    served(&places, |mut core| async move {
        core.connected(json!([])).await;
        core.until("one session listed and summed up", |core| {
            rows(core) == 1 && summary(core)["count"] == 1
        })
        .await;
        a_working_session_shows_its_title_step_and_prompt(&core);
        session.write("idle", started_ms + 5000);
        finishing_marks_it_unseen_and_asks(&mut core).await;
        child.kill().unwrap();
        child.wait().unwrap();
        its_process_ending_removes_it_at_once(&mut core).await;
        core.call("mark_seen", json!({"ids": ["s-1"]}))
            .await
            .unwrap();
    })
    .await;
    fs::remove_dir_all(places.claude_config.parent().unwrap()).ok();
}

#[tokio::test]
async fn a_working_session_holds_sleep_once_and_lets_go_when_it_stops() {
    let places = places("hold");
    let mut child = sleeper();
    let session = ClaudeSession {
        sessions: places.claude_config.join("sessions"),
        pid: child.id(),
    };
    let started_ms = now_ms();
    session.write("busy", started_ms);
    served(&places, |mut core| async move {
        core.connected(json!([])).await;
        core.until("sleep held", |core| {
            !core.asked_for("power.inhibit").is_empty()
        })
        .await;
        core.topic("arrangement.lid", json!({"shut": false})).await;
        core.topic("arrangement.lid", json!({"shut": true})).await;
        core.heard_for(UNSHOWN_STEP_WAIT).await;
        let made: Vec<&Value> = core.asked_for("power.inhibit");
        assert_eq!(made.len(), 1, "{made:?}");
        assert_eq!(made[0]["what"], json!(["sleep"]));
        assert_eq!(made[0]["icon"], "mars-ext-claude");
        assert!(made[0].get("id").is_none());
        session.write("idle", started_ms + 5000);
        core.until("sleep let go", |core| {
            !core.asked_for("power.release").is_empty()
        })
        .await;
        assert_eq!(core.asked_for("power.release"), [&json!({"id": 1})]);
        assert_eq!(core.asked_for("power.inhibit").len(), 1);
    })
    .await;
    child.kill().unwrap();
    child.wait().unwrap();
    fs::remove_dir_all(places.claude_config.parent().unwrap()).ok();
}

#[tokio::test]
async fn a_hook_is_answered_while_the_loop_waits_on_core() {
    let places = places("hook");
    let mut child = sleeper();
    let session = ClaudeSession {
        sessions: places.claude_config.join("sessions"),
        pid: child.id(),
    };
    session.write("busy", now_ms());
    served(&places, |mut core| async move {
        core.hold_back_inhibit = true;
        core.connected(json!([])).await;
        core.until("sleep asked for", |core| {
            !core.asked_for("power.inhibit").is_empty()
        })
        .await;
        let asking = json!({"app": "Code", "app_id": "code", "summary": "",
            "body": "Claude needs your permission"});
        let started = Instant::now();
        assert_eq!(core.hook("notify.incoming", asking).await, "wait");
        let other = json!({"app": "Firefox", "body": "Claude needs your permission"});
        assert_eq!(core.hook("notify.incoming", other).await, "pass");
        assert!(
            started.elapsed() < HOOK_ANSWERED_WITHIN,
            "{:?}",
            started.elapsed()
        );
        core.let_held_back_go().await;
    })
    .await;
    child.kill().unwrap();
    child.wait().unwrap();
    fs::remove_dir_all(places.claude_config.parent().unwrap()).ok();
}

fn a_working_session_shows_its_title_step_and_prompt(core: &FakeCore) {
    let row = core.row("s-1").unwrap();
    assert_eq!(row["title"], "Fix the flaky test");
    assert_eq!(row["status"], "busy");
    assert_eq!(row["sub"], "proj.x · Run cargo test · just now");
    assert_eq!(row["prompt"], "You: “please fix the test”");
    assert_eq!(row["icons"], json!(["utilities-terminal"]));
    let summary = summary(core);
    assert_eq!(
        (summary["state"].as_str(), summary["count"].as_i64()),
        (Some("working"), Some(1))
    );
    assert_eq!(
        summary["busy_text"],
        "Claude is still working · the laptop sleeps once it's done"
    );
}

async fn finishing_marks_it_unseen_and_asks(core: &mut FakeCore) {
    let started = Instant::now();
    core.until("the session finished", |core| {
        summary(core)["state"] == "needs"
    })
    .await;
    let row = core.row("s-1").unwrap();
    assert_eq!(
        (row["unseen"].as_bool(), row["badge"].as_str()),
        (Some(true), Some("\u{f012c}"))
    );
    assert_eq!(row["sub"], "proj.x · finished just now");
    assert_eq!(summary(core)["asked"], 1);
    assert!(started.elapsed() < FINISHED_WITHIN);
}

async fn its_process_ending_removes_it_at_once(core: &mut FakeCore) {
    let started = Instant::now();
    core.until("the session gone", |core| rows(core) == 0).await;
    assert!(
        started.elapsed() < GONE_WITHIN,
        "pidfd: {:?}",
        started.elapsed()
    );
    core.until("all quiet", |core| summary(core)["state"] == "quiet")
        .await;
    assert_eq!(summary(core)["summary"], "Claude Code");
}

fn step(tool: &str, input: &Value) -> String {
    let line = json!({"type": "assistant", "message": {"content": [{"type": "tool_use",
        "name": tool, "input": input}]}});
    format!("{line}\n")
}

fn sub(core: &FakeCore) -> &str {
    core.row("s-2")
        .and_then(|row| row["sub"].as_str())
        .unwrap_or_default()
}

fn append(transcript: &Path, text: &str) {
    OpenOptions::new()
        .append(true)
        .open(transcript)
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
}

#[tokio::test]
async fn steps_follow_while_the_bar_tooltip_shows() {
    let places = places("tooltip");
    let mut child = sleeper();
    let pid = child.id();
    let now_ms = now_ms();
    let file = json!({"pid": pid, "sessionId": "s-2", "cwd": "/w/p",
        "startedAt": now_ms - 10_000, "procStart": proc_start(pid), "status": "busy",
        "statusUpdatedAt": now_ms});
    let sessions = places.claude_config.join("sessions");
    fs::write(sessions.join(format!("{pid}.json")), file.to_string()).unwrap();
    let transcript = places.claude_config.join("projects/-w-p/s-2.jsonl");
    fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    fs::write(
        &transcript,
        step("Read", &json!({"file_path": "/a/first.rs"})),
    )
    .unwrap();
    served(&places, |mut core| async move {
        core.connected(json!([])).await;
        core.until("the first step", |core| {
            sub(core).starts_with("Read first.rs")
        })
        .await;
        append(
            &transcript,
            &step("Edit", &json!({"file_path": "/a/second.rs"})),
        );
        core.heard_for(UNSHOWN_STEP_WAIT).await;
        assert!(sub(&core).starts_with("Read first.rs"), "{}", sub(&core));
        core.shown(&["ext.claude.tooltip"]).await;
        core.until("the step while shown", |core| {
            sub(core).starts_with("Edit second.rs")
        })
        .await;
        append(
            &transcript,
            &step("Write", &json!({"file_path": "/a/third.rs"})),
        );
        core.until("the next step while shown", |core| {
            sub(core).starts_with("Write third.rs")
        })
        .await;
    })
    .await;
    child.kill().unwrap();
    child.wait().unwrap();
    fs::remove_dir_all(places.claude_config.parent().unwrap()).ok();
}
