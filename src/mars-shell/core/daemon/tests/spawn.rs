#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use common::user_manager::{FakeUserManager, ScopeStart};
use common::{Bus, BusKind, Core, LONG_WAIT, eventually, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::json;

const APP_SLICE: &str = "app-graphical.slice";

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("mars-core-spawn-{}-{name}", std::process::id()));
    common::remove_dir_if_present(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn fake(bin: &Path, log: &Path, name: &str) {
    let script = format!(
        r#"#!/bin/sh
[ "${{1-}}" = --print-id ] && exit 1
in=no; [ /proc/$$/fd/0 -ef /dev/null ] && in=null
o=no; [ /proc/$$/fd/1 -ef /dev/null ] && o=null
e=no; [ /proc/$$/fd/2 -ef /dev/null ] && e=null
f="{log}/{name}.$$"
{{
  printf 'prog={name}\n'
  for a in "$@"; do printf 'arg=%s\n' "$a"; done
  printf 'stdio=%s %s %s\n' "$in" "$o" "$e"
  printf 'cwd=%s\n' "$(pwd -P)"
  printf 'LD_PRELOAD=%s\n' "${{LD_PRELOAD-unset}}"
  printf 'PYTHONPATH=%s\n' "${{PYTHONPATH-unset}}"
  printf 'XDG_ACTIVATION_TOKEN=%s\n' "${{XDG_ACTIVATION_TOKEN-unset}}"
  printf 'DESKTOP_STARTUP_ID=%s\n' "${{DESKTOP_STARTUP_ID-unset}}"
  printf 'XDG_STATE_HOME=%s\n' "${{XDG_STATE_HOME-unset}}"
  printf 'XDG_CACHE_HOME=%s\n' "${{XDG_CACHE_HOME-unset}}"
  printf 'MARS_CORE_USER=%s\n' "${{MARS_CORE_USER_XDG_STATE_HOME-unset}}"
  printf 'pid=%s\n' "$$"
  read -r stat < /proc/$$/stat
  set -- $stat
  printf 'sid=%s\n' "$6"
  printf 'end=1\n'
}} > "$f"
"#,
        log = log.display()
    );
    let p = bin.join(name);
    std::fs::write(&p, script).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn starts(log: &Path) -> Vec<BTreeMap<String, String>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(log).unwrap().flatten() {
        let text = std::fs::read_to_string(e.path()).unwrap_or_default();
        if !text.contains("end=1\n") {
            continue;
        }
        let mut m: BTreeMap<String, String> = BTreeMap::new();
        for line in text.lines() {
            let (k, v) = line.split_once('=').unwrap();
            match m.get_mut(k) {
                Some(old) if k == "arg" => {
                    old.push('\n');
                    old.push_str(v);
                }
                _ => {
                    m.insert(k.to_string(), v.to_string());
                }
            }
        }
        out.push(m);
    }
    out
}

#[track_caller]
fn started(log: &Path, prog: &str, args: &[&str]) -> BTreeMap<String, String> {
    let want = args.join("\n");
    let mut found = None;
    eventually(LONG_WAIT, || {
        found = starts(log).into_iter().find(|start| {
            start["prog"] == prog && start.get("arg").map_or("", String::as_str) == want
        });
        found.is_some()
    });
    let m = found.unwrap();
    std::fs::remove_file(log.join(format!("{prog}.{}", m["pid"]))).unwrap();
    m
}

#[track_caller]
fn reaped(pid: &str) {
    eventually(LONG_WAIT, || !Path::new(&format!("/proc/{pid}")).exists());
}

fn session_of(core: &Core) -> String {
    let pid = std::fs::read_to_string(core.dir.join("core.pid")).unwrap();
    std::fs::read_to_string(format!("/proc/{}/stat", pid.trim()))
        .unwrap()
        .split(' ')
        .nth(5)
        .unwrap()
        .to_string()
}

const FIREFOX_ENTRY: &str = "[Desktop Entry]
Type=Application
Name=Firefox
GenericName=Web Browser
Exec=firefox %u
Actions=new-window;

[Desktop Action new-window]
Name=New Window
Exec=firefox --new-window
";

const BTOP_ENTRY: &str = "[Desktop Entry]
Type=Application
Name=btop++
Exec=btop
Terminal=true
";

const PICTURES_ENTRY: &str = "[Desktop Entry]
Type=Application
Name=Pictures
Exec=pictures %f
MimeType=image/png;
";

struct Dirs {
    home: PathBuf,
    user_state: PathBuf,
    log: PathBuf,
    work: PathBuf,
    data: PathBuf,
}

struct Table {
    dirs: Dirs,
    bin: PathBuf,
    core: Core,
    manager: FakeUserManager,
}

impl Table {
    fn new() -> Table {
        Table::running("spawn")
    }

    fn running(modules: &str) -> Table {
        let scratch = |name: &str| scratch(&format!("{modules}-{name}"));
        let dirs = Dirs {
            home: scratch("home"),
            user_state: scratch("user-state"),
            log: scratch("log"),
            work: scratch("work"),
            data: scratch("data"),
        };
        let bin = scratch("bin");
        for name in [
            "xdg-terminal-exec",
            "plain-tool",
            "pavucontrol",
            "xdg-open",
            "firefox",
            "btop",
            "pictures",
            "refused-tool",
        ] {
            fake(&bin, &dirs.log, name);
        }
        let applications = dirs.data.join("applications");
        std::fs::create_dir_all(&applications).unwrap();
        std::fs::write(applications.join("firefox.desktop"), FIREFOX_ENTRY).unwrap();
        std::fs::write(applications.join("btop.desktop"), BTOP_ENTRY).unwrap();
        std::fs::write(applications.join("pictures.desktop"), PICTURES_ENTRY).unwrap();
        let mime = dirs.data.join("mime");
        std::fs::create_dir_all(&mime).unwrap();
        std::fs::write(mime.join("globs2"), "50:image/png:*.png\n").unwrap();
        let manager = FakeUserManager::start();
        let core = Core::start_with(
            &["--modules", modules],
            &[
                ("PATH", bin.to_str().unwrap()),
                ("HOME", dirs.home.to_str().unwrap()),
                ("XDG_CURRENT_DESKTOP", "Hyprland"),
                ("XDG_DATA_HOME", dirs.home.join("no-data").to_str().unwrap()),
                ("XDG_DATA_DIRS", dirs.data.to_str().unwrap()),
                ("DBUS_SESSION_BUS_ADDRESS", manager.address()),
                ("LD_PRELOAD", ""),
                ("PYTHONPATH", "/somewhere/python"),
                ("XDG_ACTIVATION_TOKEN", "stale"),
                ("DESKTOP_STARTUP_ID", "stale"),
                ("XDG_STATE_HOME", dirs.user_state.to_str().unwrap()),
            ],
        );
        Table {
            dirs,
            bin,
            core,
            manager,
        }
    }

    fn scopes(&self) -> Vec<ScopeStart> {
        self.manager.scopes()
    }

    #[track_caller]
    fn scope_of(&self, start: &BTreeMap<String, String>) -> ScopeStart {
        let pid: u32 = start["pid"].parse().unwrap();
        self.scopes()
            .into_iter()
            .find(|scope| scope.pid == pid)
            .unwrap_or_else(|| panic!("no scope holds pid {pid}: {:?}", self.scopes()))
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        for dir in [
            &self.dirs.home,
            &self.dirs.user_state,
            &self.dirs.log,
            &self.dirs.work,
            &self.dirs.data,
            &self.bin,
        ] {
            common::remove_dir_if_present(dir);
        }
    }
}

#[track_caller]
fn assert_unit(scope: &ScopeStart, app: &str) {
    let random = scope
        .unit
        .strip_prefix(&format!("app-Hyprland-{app}-"))
        .and_then(|rest| rest.strip_suffix(".scope"))
        .unwrap_or_else(|| panic!("{} isn't a scope of {app}", scope.unit));
    assert!(
        random.len() == 8 && random.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "{}",
        scope.unit
    );
    assert_eq!(scope.slice, APP_SLICE);
}

#[test]
fn what_each_command_starts_and_how() {
    let table = Table::new();
    let mut ui = table.core.client(Role::Ui);
    an_app_is_held_until_its_own_scope_holds_it(&mut ui, &table, &session_of(&table.core));
    links_open_through_xdg_open_as_apps(&mut ui, &table);
    terminals_start_as_apps(&mut ui, &table);
    entries_start_their_exec_lines(&mut ui, &table);
    a_plain_tool_runs_as_it_is_in_its_folder(&mut ui, &table);
    what_cant_start_is_refused(&mut ui, &table);
    thread::sleep(Duration::from_millis(200));
    assert!(
        starts(&table.dirs.log).is_empty(),
        "nothing else started: {:?}",
        starts(&table.dirs.log)
    );
}

fn an_app_is_held_until_its_own_scope_holds_it(ui: &mut Client, table: &Table, core_sid: &str) {
    let dirs = &table.dirs;
    assert_eq!(
        ui.call("spawn.cmd", json!({"argv": ["pavucontrol"], "app": true}))
            .unwrap()
            .unwrap(),
        json!({})
    );
    let start = started(&dirs.log, "pavucontrol", &[]);
    let scope = table.scope_of(&start);
    assert_unit(&scope, "pavucontrol");
    assert_eq!(scope.description, "pavucontrol");
    assert_eq!(scope.source_path, None);
    assert_eq!(
        std::fs::canonicalize(&scope.exe_while_held).unwrap(),
        std::fs::canonicalize(env!("CARGO_BIN_EXE_mars-core")).unwrap(),
        "not yet exec'd while the scope was made"
    );
    assert_eq!(start["stdio"], "null null null");
    assert_eq!(start["sid"], start["pid"], "a session of its own (setsid)");
    assert_ne!(start["sid"], core_sid);
    assert_eq!(
        start["cwd"],
        std::fs::canonicalize(&dirs.home).unwrap().to_str().unwrap(),
        "in the home folder"
    );
    assert_eq!(
        (start["LD_PRELOAD"].as_str(), start["PYTHONPATH"].as_str()),
        ("unset", "unset")
    );
    assert_eq!(
        (
            start["XDG_ACTIVATION_TOKEN"].as_str(),
            start["DESKTOP_STARTUP_ID"].as_str()
        ),
        ("unset", "unset"),
        "no stale token"
    );
    assert_eq!(
        start["XDG_STATE_HOME"],
        dirs.user_state.to_str().unwrap(),
        "the user's own, not core's scratch"
    );
    let user_cache = std::env::var("XDG_CACHE_HOME").unwrap_or_else(|_| "unset".into());
    assert_eq!(start["XDG_CACHE_HOME"], user_cache);
    assert_eq!(start["MARS_CORE_USER"], "unset");
    reaped(&start["pid"]);
}

fn links_open_through_xdg_open_as_apps(ui: &mut Client, table: &Table) {
    let log = &table.dirs.log;
    ui.call(
        "spawn.cmd",
        json!({"argv": ["xdg-open", "https://example.org/a?b=c&d"], "app": true}),
    )
    .unwrap()
    .unwrap();
    let start = started(log, "xdg-open", &["https://example.org/a?b=c&d"]);
    assert_unit(&table.scope_of(&start), "xdg\\x2dopen");
    ui.call(
        "spawn.open",
        json!({"uri": "https://calendar.google.com/calendar/r/settings", "token": "tok-1"}),
    )
    .unwrap()
    .unwrap();
    let start = started(
        log,
        "xdg-open",
        &["https://calendar.google.com/calendar/r/settings"],
    );
    assert_eq!(start["XDG_ACTIVATION_TOKEN"], "tok-1", "the ui's token");
    table.scope_of(&start);
}

fn terminals_start_as_apps(ui: &mut Client, table: &Table) {
    ui.call("spawn.cmd", json!({"argv": ["btop"], "terminal": true}))
        .unwrap()
        .unwrap();
    let start = started(&table.dirs.log, "xdg-terminal-exec", &["-e", "btop"]);
    assert_unit(&table.scope_of(&start), r"xdg\x2dterminal\x2dexec");
}

fn entries_start_their_exec_lines(ui: &mut Client, table: &Table) {
    let log = &table.dirs.log;
    ui.call(
        "spawn.app",
        json!({"desktop_id": "firefox.desktop", "action": "new-window"}),
    )
    .unwrap()
    .unwrap();
    let start = started(log, "firefox", &["--new-window"]);
    let scope = table.scope_of(&start);
    assert_unit(&scope, "firefox");
    assert_eq!(scope.description, "Firefox - Web Browser");
    let entry = table.dirs.data.join("applications/firefox.desktop");
    assert_eq!(scope.source_path.as_deref(), entry.to_str());
    ui.call(
        "spawn.app",
        json!({"desktop_id": "firefox.desktop", "files": ["/t/a b.html"]}),
    )
    .unwrap()
    .unwrap();
    started(log, "firefox", &["file:///t/a%20b.html"]);
    ui.call("spawn.app", json!({"desktop_id": "btop.desktop"}))
        .unwrap()
        .unwrap();
    let start = started(log, "xdg-terminal-exec", &["-e", "btop"]);
    let scope = table.scope_of(&start);
    assert_unit(&scope, "btop");
    assert_eq!(scope.description, "btop++");
}

fn a_plain_tool_runs_as_it_is_in_its_folder(ui: &mut Client, table: &Table) {
    let work = &table.dirs.work;
    ui.call(
        "spawn.cmd",
        json!({"argv": ["plain-tool", "a b", ""], "cwd": work.to_str().unwrap()}),
    )
    .unwrap()
    .unwrap();
    let start = started(&table.dirs.log, "plain-tool", &["a b", ""]);
    assert_eq!(
        start["cwd"],
        std::fs::canonicalize(work).unwrap().to_str().unwrap()
    );
    assert_eq!(start["sid"], start["pid"]);
    let pid: u32 = start["pid"].parse().unwrap();
    assert!(
        table.scopes().iter().all(|scope| scope.pid != pid),
        "no scope of its own"
    );
    reaped(&start["pid"]);
}

fn what_cant_start_is_refused(ui: &mut Client, table: &Table) {
    let error = ui
        .call("spawn.cmd", json!({"argv": ["refused-tool"], "app": true}))
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code, "failed");
    assert!(error.msg.starts_with("refused-tool: "), "{}", error.msg);
    let held = table.manager.refused_pids();
    assert_eq!(held.len(), 1);
    reaped(&held[0].to_string());
    let error = ui
        .call("spawn.cmd", json!({"argv": ["not-there"]}))
        .unwrap()
        .unwrap_err();
    assert_eq!(
        (error.code.as_str(), error.msg.as_str()),
        ("failed", "not-there: No such file or directory")
    );
    let error = ui
        .call(
            "spawn.cmd",
            json!({"argv": ["plain-tool"], "cwd": "/no/such/folder"}),
        )
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code, "bad_request");
    for (args, code) in [
        (json!({"desktop_id": "nothing.desktop"}), "not_found"),
        (
            json!({"desktop_id": "firefox.desktop", "action": "print"}),
            "not_found",
        ),
        (
            json!({"desktop_id": "btop.desktop", "files": ["/a"]}),
            "failed",
        ),
    ] {
        assert_eq!(
            ui.call("spawn.app", args.clone())
                .unwrap()
                .unwrap_err()
                .code,
            code,
            "{args}"
        );
    }
    assert_eq!(
        ui.call("spawn.cmd", json!({"argv": []}))
            .unwrap()
            .unwrap_err()
            .code,
        "bad_request"
    );
}

#[test]
fn without_a_user_manager_an_app_is_refused_and_never_runs() {
    let log = scratch("log2");
    let bin = scratch("bin2");
    fake(&bin, &log, "pavucontrol");
    let bus = Bus::start(BusKind::Session);
    let core = Core::start_with(
        &["--modules", "spawn"],
        &[
            ("PATH", bin.to_str().unwrap()),
            ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
        ],
    );
    let mut ui = core.client(Role::Ui);
    let error = ui
        .call("spawn.cmd", json!({"argv": ["pavucontrol"], "app": true}))
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code, "failed");
    thread::sleep(Duration::from_millis(300));
    assert!(starts(&log).is_empty(), "{:?}", starts(&log));
    drop(core);
    for d in [log, bin] {
        common::remove_dir_if_present(&d);
    }
}

#[test]
fn observe_mode_starts_nothing() {
    let log = scratch("log3");
    let bin = scratch("bin3");
    for name in ["pavucontrol", "xdg-terminal-exec", "xdg-open"] {
        fake(&bin, &log, name);
    }
    let core = Core::start_with(
        &["--modules", "spawn", "--observe"],
        &[("PATH", bin.to_str().unwrap())],
    );
    let mut ui = core.client(Role::Ui);
    for (verb, args) in [
        ("spawn.cmd", json!({"argv": ["pavucontrol"], "app": true})),
        ("spawn.cmd", json!({"argv": ["btop"], "terminal": true})),
        (
            "spawn.cmd",
            json!({"argv": ["xdg-open", "https://example.org"]}),
        ),
        ("spawn.open", json!({"uri": "https://example.org"})),
        ("spawn.app", json!({"desktop_id": "firefox.desktop"})),
        ("spawn.cmd", json!({})),
    ] {
        assert_eq!(
            ui.call(verb, args).unwrap().unwrap_err().code,
            "denied",
            "{verb}"
        );
    }
    thread::sleep(Duration::from_millis(300));
    assert_eq!(
        std::fs::read_dir(&log).unwrap().count(),
        0,
        "nothing started"
    );
    drop(core);
    for d in [log, bin] {
        common::remove_dir_if_present(&d);
    }
}

fn note(core: &Core, summary: &str) -> Option<serde_json::Value> {
    snap(&core.socket(), "notify.list")
        .as_array()?
        .iter()
        .find(|note| note["summary"] == summary)
        .cloned()
}

#[track_caller]
fn click_note_of(core: &Core, kept: &str, shot: &Path, summary: &str) {
    UnixDatagram::unbound()
        .unwrap()
        .send_to(
            format!("send\0capture\0taken\0{kept}\0{}", shot.display()).as_bytes(),
            core.front(),
        )
        .unwrap();
    eventually(LONG_WAIT, || note(core, summary).is_some());
    let note = note(core, summary).unwrap();
    assert_eq!(note["app"], "Screenshot");
    assert_eq!(note["default"], true);
    core.client(Role::Ctl)
        .call("notify.invoke", json!({"id": note["id"], "key": "default"}))
        .unwrap()
        .unwrap();
}

#[test]
fn a_click_on_a_screenshots_note_opens_that_picture() {
    let table = Table::running("spawn,handlers,notify,capture");
    let shot = table.dirs.work.join("a shot.png");
    std::fs::write(&shot, b"png").unwrap();
    let path = shot.to_str().unwrap();

    click_note_of(&table.core, "saved", &shot, "Screenshot saved");
    started(&table.dirs.log, "pictures", &[path]);
    click_note_of(&table.core, "copied", &shot, "Screenshot copied");
    started(&table.dirs.log, "pictures", &[path]);

    std::fs::remove_file(&shot).unwrap();
    eventually(LONG_WAIT, || {
        note(&table.core, "Screenshot saved").is_none()
    });
    click_note_of(&table.core, "saved", &shot, "Screenshot saved");
    eventually(LONG_WAIT, || {
        note(&table.core, "Screenshot not found").is_some()
    });
}
