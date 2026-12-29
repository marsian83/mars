#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Child;
use std::process::Command;
use std::time::Duration;

use common::FakeCore;
use common::now_ms;
use common::places_in;
use common::proc_start;
use common::served;
use mars_ext_claude::Places;
use serde_json::Value;
use serde_json::json;
use tokio::runtime::Runtime;
use tokio::time;

const NO_SUCH_PID: i64 = 4_000_000;
const DONE_AGO_MS: i64 = 60_000;
const CODE_WAIT: Duration = Duration::from_secs(2);
const CODE_POLL: Duration = Duration::from_millis(20);

struct Scratch {
    root: PathBuf,
    code_log: PathBuf,
    ssh_log: PathBuf,
    ssh_config: PathBuf,
}

#[test]
fn sessions_are_jumped_to_marked_seen_and_followed_over_ssh() {
    let root = env::temp_dir().join(format!("mars-ext-claude-act-{}", process::id()));
    fs::remove_dir_all(&root).ok();
    let scratch = Scratch {
        code_log: root.join("code.log"),
        ssh_log: root.join("ssh.log"),
        ssh_config: root.join("home/.ssh/config"),
        root,
    };
    let bin = scratch.root.join("bin");
    fake_code(&bin, &scratch.code_log);
    fake_ssh(&bin, &scratch.ssh_log);
    let path = format!("{}:/usr/bin:/bin", bin.display());
    fs::create_dir_all(scratch.ssh_config.parent().unwrap()).unwrap();
    fs::write(&scratch.ssh_config, "").unwrap();
    // SAFETY: this file's one test sets this before it starts any thread or the runtime.
    unsafe {
        env::set_var("PATH", path);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    local_sessions(&runtime, &scratch);
    fs::remove_file(&scratch.code_log).ok();
    fs::remove_file(&scratch.ssh_log).ok();
    remote_sessions(&runtime, &scratch);
    fs::remove_dir_all(&scratch.root).ok();
}

fn local_sessions(runtime: &Runtime, scratch: &Scratch) {
    let places = places_in(&scratch.root.join("local"));
    let sessions = places.claude_config.join("sessions");
    let (mut editor, mut terminal, mut afar) = (sleeper(), sleeper(), sleeper());
    let done_at = now_ms() - DONE_AGO_MS;
    write_session(&sessions, &editor, "s-editor", "claude-vscode", done_at);
    write_session(&sessions, &terminal, "s-terminal", "cli", done_at);
    write_session(&sessions, &afar, "s-afar", "sdk-cli", done_at);
    write_title(&places.claude_config, "s-editor", "Fix the login test");
    let seen = places.state.join("claude-seen.json");
    runtime.block_on(served(&places, |mut core| async move {
        core.connected(clients(process::id())).await;
        core.until("both sessions unseen", |core| {
            unseen(core, "s-editor") == Some(true) && unseen(core, "s-terminal") == Some(true)
        })
        .await;
        jump_finds_each_kind_of_window(&mut core, &scratch.code_log).await;
        seen_is_kept_in_its_file(&mut core, &seen, done_at).await;
    }));
    for child in [&mut editor, &mut terminal, &mut afar] {
        child.kill().unwrap();
        child.wait().unwrap();
    }
}

async fn jump_finds_each_kind_of_window(core: &mut FakeCore, code_log: &Path) {
    let found = core.call("jump", json!({"id": "s-editor"})).await.unwrap();
    assert_eq!(found, json!({"found": true}));
    assert_eq!(
        core.focused(),
        ["0xa2"],
        "the local window showing the chat, not the Remote-SSH one or the other folder"
    );
    assert_eq!(
        code_calls(code_log, 1).await,
        ["--open-url vscode://anthropic.claude-code/open?session=s-editor"]
    );

    let found = core
        .call("jump", json!({"id": "s-terminal"}))
        .await
        .unwrap();
    assert_eq!(found, json!({"found": true}));
    assert_eq!(
        core.focused().last(),
        Some(&"0xb1"),
        "the terminal whose process is the session's ancestor"
    );
    assert_eq!(
        code_calls(code_log, 1).await.len(),
        1,
        "a terminal session sends no link"
    );

    let found = core.call("jump", json!({"id": "s-afar"})).await.unwrap();
    assert_eq!(found, json!({"found": true}));
    assert_eq!(
        core.asked_for("spawn.open"),
        [&json!({"uri": "https://claude.ai/code/session_safar"})],
        "its own page: VS Code on its folder can't show it, and its server's terminal doesn't"
    );
    assert_eq!(code_calls(code_log, 1).await.len(), 1);

    let missed = core.call("jump", json!({"id": "nobody"})).await.unwrap();
    assert_eq!(missed, json!({"found": false}));
    assert_eq!(core.focused().len(), 2);
}

async fn seen_is_kept_in_its_file(core: &mut FakeCore, seen: &Path, done_at: i64) {
    core.call("mark_seen", json!({"ids": ["s-editor", "nobody"]}))
        .await
        .unwrap();
    let done_at = done_at as f64 / 1000.0;
    let seen_of = |id: &str| read_seen(seen)[id].as_f64();
    assert_eq!(seen_of("s-editor"), Some(done_at));
    assert_eq!(seen_of("s-terminal"), Some(0.0), "noticed, not seen");
    core.until("s-editor seen", |core| {
        unseen(core, "s-editor") == Some(false) && unseen(core, "s-terminal") == Some(true)
    })
    .await;
    core.call("mark_seen", json!({"ids": ["s-terminal"]}))
        .await
        .unwrap();
    assert_eq!(seen_of("s-terminal"), Some(done_at));
    assert_eq!(
        core.call("mark_seen", json!({})).await.unwrap_err(),
        "bad_request"
    );
    assert_eq!(seen_of("s-editor"), Some(done_at));
    assert_eq!(seen_of("s-afar"), Some(0.0));
    core.call("later", json!({})).await.unwrap();
}

fn remote_sessions(runtime: &Runtime, scratch: &Scratch) {
    let places = Places {
        home: scratch.root.join("home"),
        ..places_in(&scratch.root.join("remote"))
    };
    runtime.block_on(served(&places, |mut core| async move {
        core.connected(clients(0)).await;
        core.until("the remote session's title", |core| {
            core.row("s-remote")
                .is_some_and(|row| row["title"] == "Remote task")
        })
        .await;
        let row = core.row("s-remote").unwrap();
        assert_eq!(row["status"], "busy");
        assert_eq!(row["vscode"], true);
        assert_eq!(row["project"], "proj");
        assert_eq!(
            core.rows().len(),
            1,
            "a reused pid, a script and a dead process are not listed"
        );
        one_connection_per_host(scratch);
        jump_goes_to_the_remote_window(&mut core, &scratch.code_log).await;
        let without_remote: Vec<Value> = clients(0)
            .as_array()
            .unwrap()
            .iter()
            .filter(|window| window["id"] != "0xa3")
            .cloned()
            .collect();
        core.topic("hypr.clients", Value::from(without_remote))
            .await;
        core.until("the remote session gone with its window", |core| {
            core.row("s-remote").is_none()
        })
        .await;
    }));
}

fn one_connection_per_host(scratch: &Scratch) {
    let started = fs::read_to_string(&scratch.ssh_log).unwrap();
    let started: Vec<&str> = started
        .lines()
        .filter(|line| line.starts_with("-T "))
        .collect();
    assert_eq!(started.len(), 1, "one connection for the one host");
    let options = format!(
        "-T -F {} -o BatchMode=yes -o ConnectTimeout=15 -o ServerAliveInterval=30 \
         -o ServerAliveCountMax=3 devbox bash -c ",
        scratch.ssh_config.display()
    );
    assert!(started[0].starts_with(&options), "{}", started[0]);
}

async fn jump_goes_to_the_remote_window(core: &mut FakeCore, code_log: &Path) {
    let found = core.call("jump", json!({"id": "s-remote"})).await.unwrap();
    assert_eq!(found, json!({"found": true}));
    assert_eq!(
        core.focused(),
        ["0xa3"],
        "the Remote-SSH window of that host, not the local one on the same folder"
    );
    assert_eq!(
        code_calls(code_log, 1).await,
        ["--open-url vscode://anthropic.claude-code/open?session=s-remote"]
    );
}

fn unseen(core: &FakeCore, id: &str) -> Option<bool> {
    core.row(id)?["unseen"].as_bool()
}

fn clients(terminal_pid: u32) -> Value {
    json!([
        {"id": "0xa1", "class": "code", "title": "other · main.rs", "pid": NO_SUCH_PID,
         "focus_history": 0},
        {"id": "0xa2", "class": "Code", "title": "proj · Fix the login test",
         "pid": NO_SUCH_PID, "focus_history": 3},
        {"id": "0xa3", "class": "code", "title": "proj [SSH: devbox] · Fix the login test",
         "pid": NO_SUCH_PID, "focus_history": 1},
        {"id": "0xb1", "class": "ghostty", "title": "claude", "pid": terminal_pid,
         "focus_history": 2},
    ])
}

async fn code_calls(log: &Path, at_least: usize) -> Vec<String> {
    let read = || -> Vec<String> {
        fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    };
    let written = async {
        while read().len() < at_least {
            time::sleep(CODE_POLL).await;
        }
    };
    time::timeout(CODE_WAIT, written).await.ok();
    read()
}

fn read_seen(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn sleeper() -> Child {
    Command::new("sleep").arg("60").spawn().unwrap()
}

fn write_session(sessions: &Path, child: &Child, id: &str, entrypoint: &str, status_at: i64) {
    let file = json!({"pid": child.id(), "sessionId": id, "cwd": "/home/someone/proj",
        "startedAt": 1_700_000_000_000_i64, "procStart": proc_start(child.id()),
        "kind": "interactive", "entrypoint": entrypoint, "status": "idle",
        "statusUpdatedAt": status_at, "bridgeSessionId": format!("cse_{}", id.replace('-', ""))});
    fs::write(
        sessions.join(format!("{}.json", child.id())),
        file.to_string(),
    )
    .unwrap();
}

fn write_title(config: &Path, id: &str, title: &str) {
    let folder = config.join("projects/-home-someone-proj");
    fs::create_dir_all(&folder).unwrap();
    let line = json!({"type": "ai-title", "aiTitle": title});
    fs::write(folder.join(format!("{id}.jsonl")), format!("{line}\n")).unwrap();
}

fn executable(path: &Path, script: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn fake_code(bin: &Path, log: &Path) {
    executable(
        &bin.join("code"),
        &format!("echo \"$@\" >> {}", log.display()),
    );
}

fn fake_ssh(bin: &Path, log: &Path) {
    let remote = json!({"pid": 4242, "sessionId": "s-remote", "cwd": "/home/dev/proj",
        "startedAt": 1_700_000_000_000_i64, "procStart": "777", "kind": "interactive",
        "entrypoint": "claude-vscode", "status": "busy",
        "statusUpdatedAt": now_ms() - DONE_AGO_MS});
    let mismatched = json!({"pid": 4243, "sessionId": "s-reused", "cwd": "/home/dev/proj",
        "procStart": "1", "kind": "interactive", "status": "busy"});
    let script_run = json!({"pid": 4244, "sessionId": "s-script", "cwd": "/home/dev/proj",
        "procStart": "777", "kind": "sdk-cli", "status": "busy"});
    let dead = json!({"pid": 4245, "sessionId": "s-dead", "cwd": "/home/dev/proj",
        "status": "busy"});
    let step = json!({"type": "assistant", "message": {"content": [{"type": "tool_use",
        "name": "Bash", "input": {"command": "cargo test", "description": "Run the tests"}}]}});
    let title = json!({"type": "ai-title", "aiTitle": "Remote task"});
    let mut lines = vec![
        format!("printf '%s\\n' \"$*\" >> {}", log.display()),
        "printf 'L\\n'".to_string(),
    ];
    for (pid, start, body) in [
        (4242, "777", &remote),
        (4243, "777", &mismatched),
        (4244, "777", &script_run),
        (4245, "-", &dead),
    ] {
        lines.push(format!("printf 'S {pid} {start} %s\\n' '{body}'"));
    }
    lines.push("printf '.\\n'".to_string());
    lines.push("printf 'T s-remote\\n'".to_string());
    for line in [title, step] {
        lines.push(format!("printf '%s\\n' '{line}'"));
    }
    lines.push("printf '.\\n'".to_string());
    lines.push("cat > /dev/null".to_string());
    executable(&bin.join("ssh"), &lines.join("\n"));
}
