#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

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

use common::FakeCore;
use common::now_ms;
use common::places;
use common::proc_start;
use common::served;
use mars_ext_claude::Places;
use serde_json::Value;
use serde_json::json;

const FINISHED_WITHIN: Duration = Duration::from_secs(1);
const GONE_WITHIN: Duration = Duration::from_millis(500);
const UNSHOWN_STEP_WAIT: Duration = Duration::from_millis(800);
const SETTLED: Duration = Duration::from_millis(300);
const MINUTE_MS: i64 = 60_000;
const HOOK_ANSWERED_WITHIN: Duration = Duration::from_millis(200);

fn sleeper() -> Child {
    Command::new("sleep").arg("60").spawn().unwrap()
}

struct ClaudeSession {
    sessions: PathBuf,
    id: &'static str,
    pid: u32,
}

impl ClaudeSession {
    fn of(places: &Places, id: &'static str, child: &Child) -> ClaudeSession {
        ClaudeSession {
            sessions: places.claude_config.join("sessions"),
            id,
            pid: child.id(),
        }
    }

    fn write(&self, status: &str, at: i64) {
        self.put(status, None, at);
    }

    fn wait_for(&self, what: &str, at: i64) {
        self.put("waiting", Some(what), at);
    }

    fn put(&self, status: &str, waiting_for: Option<&str>, at: i64) {
        let file = json!({"pid": self.pid, "sessionId": self.id, "cwd": "/home/someone/proj.x",
            "startedAt": 1_700_000_000_000_i64, "procStart": proc_start(self.pid),
            "kind": "interactive", "entrypoint": "cli", "status": status,
            "waitingFor": waiting_for, "statusUpdatedAt": at});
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
    let session = ClaudeSession::of(&places, "s-1", &child);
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
    let session = ClaudeSession::of(&places, "s-1", &child);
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
    let session = ClaudeSession::of(&places, "s-1", &child);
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

fn unseen(core: &FakeCore, id: &str) -> Option<bool> {
    core.row(id)?["unseen"].as_bool()
}

fn status<'core>(core: &'core FakeCore, id: &str) -> Option<&'core str> {
    core.row(id)?["status"].as_str()
}

fn ended(places: &Places, children: &mut [Child]) {
    for child in children {
        child.kill().unwrap();
        child.wait().unwrap();
    }
    fs::remove_dir_all(places.claude_config.parent().unwrap()).ok();
}

#[tokio::test]
async fn a_menu_of_your_own_is_no_ask_and_reads_its_chat() {
    let places = places("own-menu");
    let child = sleeper();
    let session = ClaudeSession::of(&places, "s-1", &child);
    let now = now_ms();
    session.write("busy", now);
    served(&places, |mut core| async move {
        core.connected(json!([])).await;
        core.until("it works", |core| status(core, "s-1") == Some("busy"))
            .await;
        session.write("idle", now + 1);
        core.until("it finished", |core| {
            unseen(core, "s-1") == Some(true) && summary(core)["asked"] == 1
        })
        .await;
        session.wait_for("dialog open", now + 2);
        core.until("its menu read it", |core| {
            unseen(core, "s-1") == Some(false) && summary(core)["state"] == "quiet"
        })
        .await;
        assert_eq!(status(&core, "s-1"), Some("idle"));
        session.write("idle", now + 3);
        core.heard_for(SETTLED).await;
        assert_eq!(unseen(&core, "s-1"), Some(false), "the menu closed");
        session.wait_for("dialog open", now + 4);
        core.heard_for(SETTLED).await;
        assert_eq!(
            (&summary(&core)["asked"], &summary(&core)["questions"]),
            (&json!(1), &json!(0))
        );
        session.write("busy", now + 5);
        core.until("a turn from the menu", |core| {
            status(core, "s-1") == Some("busy")
        })
        .await;
        session.write("idle", now + 6);
        core.until("that turn's end is news", |core| {
            unseen(core, "s-1") == Some(true) && summary(core)["asked"] == 2
        })
        .await;
    })
    .await;
    ended(&places, &mut [child]);
}

#[tokio::test]
async fn a_dialog_that_comes_out_of_a_turn_asks() {
    let places = places("notice");
    let child = sleeper();
    let session = ClaudeSession::of(&places, "s-1", &child);
    let now = now_ms();
    session.write("busy", now);
    served(&places, |mut core| async move {
        core.connected(json!([])).await;
        core.until("it works", |core| status(core, "s-1") == Some("busy"))
            .await;
        session.wait_for("dialog open", now + 1);
        core.until("it asks", |core| {
            status(core, "s-1") == Some("waiting")
                && summary(core)["asked"] == 1
                && summary(core)["questions"] == 1
        })
        .await;
    })
    .await;
    ended(&places, &mut [child]);
}

#[tokio::test]
async fn a_restart_keeps_what_was_read_and_what_was_not() {
    let places = places("restart");
    let (working, done) = (sleeper(), sleeper());
    let unread = ClaudeSession::of(&places, "s-unread", &working);
    let long_done = ClaudeSession::of(&places, "s-long-done", &done);
    let now = now_ms();
    unread.write("busy", now - 50 * MINUTE_MS);
    long_done.write("idle", now - 40 * MINUTE_MS);
    let told_apart = |core: &FakeCore| {
        unseen(core, "s-unread") == Some(true) && unseen(core, "s-long-done") == Some(false)
    };
    served(&places, |mut core| async move {
        core.connected(json!([])).await;
        core.until("it works", |core| status(core, "s-unread") == Some("busy"))
            .await;
        unread.write("idle", now - 40 * MINUTE_MS);
        core.until("only the finished turn is news", told_apart)
            .await;
    })
    .await;
    served(&places, |mut core| async move {
        core.connected(json!([])).await;
        core.until("the same after a restart", told_apart).await;
        core.call("mark_seen", json!({"ids": ["s-unread"]}))
            .await
            .unwrap();
    })
    .await;
    served(&places, |mut core| async move {
        core.connected(json!([])).await;
        core.until("read stays read", |core| {
            unseen(core, "s-unread") == Some(false) && unseen(core, "s-long-done") == Some(false)
        })
        .await;
    })
    .await;
    ended(&places, &mut [working, done]);
}

#[tokio::test]
async fn a_chat_open_in_two_processes_is_one_row_and_one_ask() {
    let places = places("twice");
    let (first, second) = (sleeper(), sleeper());
    let asking = ClaudeSession::of(&places, "s-1", &first);
    let resumed = ClaudeSession::of(&places, "s-1", &second);
    let now = now_ms();
    asking.write("busy", now);
    resumed.write("idle", now + 1);
    served(&places, |mut core| async move {
        core.connected(json!([])).await;
        core.until("the working one", |core| {
            status(core, "s-1") == Some("busy")
        })
        .await;
        assert_eq!(rows(&core), 1);
        asking.wait_for("permission prompt", now + 2);
        core.until("it asks", |core| {
            status(core, "s-1") == Some("waiting") && summary(core)["asked"] == 1
        })
        .await;
        for at in [now + 3, now + 4] {
            resumed.write("idle", at);
            core.heard_for(SETTLED).await;
        }
        assert_eq!(rows(&core), 1);
        assert_eq!(status(&core, "s-1"), Some("waiting"));
        assert_eq!(summary(&core)["asked"], 1);
    })
    .await;
    ended(&places, &mut [first, second]);
}

async fn new_sessions_are_followed_after(name: &str, taken_away: fn(&Path)) {
    let places = places(name);
    let child = sleeper();
    let session = ClaudeSession::of(&places, "s-1", &child);
    served(&places, async |mut core| {
        core.connected(json!([])).await;
        core.until("the empty folder is read", |core| {
            core.published("sessions") == Some(&json!([]))
        })
        .await;
        taken_away(&places.claude_config);
        fs::create_dir_all(&session.sessions).unwrap();
        session.write("busy", now_ms());
        core.until("a session in the new folder is listed", |core| {
            status(core, "s-1") == Some("busy")
        })
        .await;
        session.write("idle", now_ms());
        core.until("its next status is noticed", |core| {
            status(core, "s-1") == Some("idle")
        })
        .await;
    })
    .await;
    ended(&places, &mut [child]);
}

#[tokio::test]
async fn sessions_are_followed_after_claudes_folder_was_deleted() {
    new_sessions_are_followed_after("deleted", |config| fs::remove_dir_all(config).unwrap()).await;
}

#[tokio::test]
async fn sessions_are_followed_after_claudes_folder_was_moved_away() {
    new_sessions_are_followed_after("moved", |config| {
        fs::rename(config, config.with_extension("old")).unwrap();
    })
    .await;
}
