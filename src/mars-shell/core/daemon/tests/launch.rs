#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::fs::symlink;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use common::application::{AppCall, Called, FakeApplication};
use common::user_manager::{FakeUserManager, ScopeStop};
use common::{Core, LONG_WAIT, SHORT_WAIT, eventually, snap};
use mars_core_proto::client::Client;
use mars_core_proto::{FromCore, Role};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};

const SIGNATURE: &str = "SIG";
const APP_ENTRY: &str = "[Desktop Entry]
Type=Application
Name=Slow App
Exec=slow-app %u
MimeType=x-scheme-handler/mars-test;
Actions=new-window;

[Desktop Action new-window]
Name=New Window
Exec=slow-app --new-window
";
const SLOW_APP: &str = "#!/bin/sh\necho \"$@\" > \"$HOME/opened\"\nexec sleep 30\n";
const SETTINGS_ENTRY: &str = "[Desktop Entry]
Type=Application
Name=Settings
Exec=mars-shell open settings
Icon=preferences-system
";
const WINDOW_PROCESS: &str = "#!/bin/sh\nexec sleep 30\n";
const ON_THE_BUS: &str = "org.example.Term";
const ON_THE_BUS_PATH: &str = "/org/example/Term";
const ON_THE_BUS_ENTRY: &str = "[Desktop Entry]
Type=Application
Name=Term
Exec=slow-app --term
DBusActivatable=true
Actions=new-window;

[Desktop Action new-window]
Name=New Window
Exec=slow-app --new-window
";
const SERVICE_FILE_ONLY: &str = "org.example.Gone";
const SERVICE_FILE_ONLY_ENTRY: &str = "[Desktop Entry]
Type=Application
Name=Gone
Exec=slow-app %u
DBusActivatable=true
";
const NEITHER: &str = "org.example.Idle";
const NEITHER_ENTRY: &str = "[Desktop Entry]
Type=Application
Name=Idle
Exec=slow-app %u
DBusActivatable=true
";
const LINK: &str = "mars-test://example/a?b=c";
const WINDOW: &str = "0x5e1f";
const RIGHT_HALF: &str = "right 963,9,947,1062 2";
const NO_DISPLAY: &str = "mars-test-no-display";

type Lines = Arc<Mutex<Vec<String>>>;
type Listeners = Arc<Mutex<Vec<UnixStream>>>;

struct FakeHyprland {
    requests: Lines,
    event_readers: Listeners,
    clients: Arc<Mutex<String>>,
    card_is_minimized: Arc<AtomicBool>,
    let_go_over: Arc<Mutex<String>>,
    refuses_to_put: Arc<AtomicBool>,
}

impl FakeHyprland {
    fn start(run: &Path) -> FakeHyprland {
        let dir = run.join("hypr").join(SIGNATURE);
        fs::create_dir_all(&dir).unwrap();
        let queries = UnixListener::bind(dir.join(".socket.sock")).unwrap();
        let events = UnixListener::bind(dir.join(".socket2.sock")).unwrap();
        let requests = Lines::default();
        let event_readers = Listeners::default();
        let clients = Arc::new(Mutex::new("[]".to_string()));
        let seen = Arc::clone(&requests);
        let open_clients = Arc::clone(&clients);
        let card_is_minimized = Arc::new(AtomicBool::new(false));
        let minimized = Arc::clone(&card_is_minimized);
        let let_go_over = Arc::new(Mutex::new(String::new()));
        let place = Arc::clone(&let_go_over);
        let refuses_to_put = Arc::new(AtomicBool::new(false));
        let refused = Arc::clone(&refuses_to_put);
        thread::spawn(move || {
            for mut stream in queries.incoming().flatten() {
                let mut buffer = [0u8; 4096];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).to_string();
                let answer = if request.starts_with("j/clients") {
                    open_clients.lock().unwrap().clone()
                } else if request.starts_with("j/") {
                    "[]".to_string()
                } else if request.contains("float.aimed()") {
                    place.lock().unwrap().clone()
                } else if request.contains("mars_float.put(") {
                    (!refused.load(Ordering::SeqCst)).to_string()
                } else if request.contains("bring_back(")
                    && !minimized.swap(false, Ordering::SeqCst)
                {
                    "error: not minimized".to_string()
                } else {
                    "ok".to_string()
                };
                stream.write_all(answer.as_bytes()).ok();
                seen.lock().unwrap().push(request);
            }
        });
        let readers = Arc::clone(&event_readers);
        thread::spawn(move || {
            for stream in events.incoming().flatten() {
                readers.lock().unwrap().push(stream);
            }
        });
        FakeHyprland {
            requests,
            event_readers,
            clients,
            card_is_minimized,
            let_go_over,
            refuses_to_put,
        }
    }

    fn open_window_of(&self, class: &str) {
        *self.clients.lock().unwrap() =
            json!([{"address": WINDOW, "class": class, "initialClass": class, "mapped": true, "pid": 1}])
                .to_string();
    }

    fn send_events(&self, lines: &[String]) {
        eventually(LONG_WAIT, || !self.event_readers.lock().unwrap().is_empty());
        for reader in self.event_readers.lock().unwrap().iter_mut() {
            for line in lines {
                writeln!(reader, "{line}").unwrap();
            }
        }
    }

    fn was_asked(&self, code: &str) -> bool {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .any(|request| request.contains(code))
    }

    fn evals(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|request| request.starts_with("eval "))
            .cloned()
            .collect()
    }
}

fn install_bus_apps(data: &Path) {
    let applications = data.join("applications");
    for (id, entry) in [
        (ON_THE_BUS, ON_THE_BUS_ENTRY),
        (SERVICE_FILE_ONLY, SERVICE_FILE_ONLY_ENTRY),
        (NEITHER, NEITHER_ENTRY),
    ] {
        fs::write(applications.join(format!("{id}.desktop")), entry).unwrap();
    }
    let services = data.join("dbus-1").join("services");
    fs::create_dir_all(&services).unwrap();
    fs::write(
        services.join(format!("{SERVICE_FILE_ONLY}.service")),
        format!("[D-BUS Service]\nName={SERVICE_FILE_ONLY}\nExec=/nonexistent\n"),
    )
    .unwrap();
}

static NEXT_DESK: AtomicUsize = AtomicUsize::new(0);

fn scratch(desk: usize, name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("mars-core-launch-{}-{desk}-{name}", process::id()));
    common::remove_dir_if_present(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct Desk {
    dirs: Vec<PathBuf>,
    hyprland: FakeHyprland,
    manager: FakeUserManager,
    core: Core,
}

impl Desk {
    fn new() -> Desk {
        let desk = NEXT_DESK.fetch_add(1, Ordering::Relaxed);
        let (run, bin, data, home) = (
            scratch(desk, "run"),
            scratch(desk, "bin"),
            scratch(desk, "data"),
            scratch(desk, "home"),
        );
        for (program, script) in [
            ("slow-app", SLOW_APP),
            ("mars-ui", WINDOW_PROCESS),
            ("mars-shell", WINDOW_PROCESS),
        ] {
            let program = bin.join(program);
            fs::write(&program, script).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        }
        symlink("/usr/bin/sleep", bin.join("sleep")).unwrap();
        let applications = data.join("applications");
        fs::create_dir_all(&applications).unwrap();
        fs::write(applications.join("slow-app.desktop"), APP_ENTRY).unwrap();
        fs::write(
            applications.join("com.marslinux.settings.desktop"),
            SETTINGS_ENTRY,
        )
        .unwrap();
        install_bus_apps(&data);
        let hyprland = FakeHyprland::start(&run);
        let manager = FakeUserManager::start();
        let path = bin.display().to_string();
        let core = Core::start_with(
            &["--modules", "spawn,launch,hypr,settings,dock"],
            &[
                ("PATH", &path),
                ("HOME", home.to_str().unwrap()),
                ("XDG_RUNTIME_DIR", run.to_str().unwrap()),
                ("HYPRLAND_INSTANCE_SIGNATURE", SIGNATURE),
                ("XDG_CURRENT_DESKTOP", "Hyprland"),
                ("XDG_DATA_HOME", home.join("no-data").to_str().unwrap()),
                ("XDG_CONFIG_HOME", home.join("config").to_str().unwrap()),
                ("XDG_CONFIG_DIRS", home.join("etc").to_str().unwrap()),
                ("WAYLAND_DISPLAY", NO_DISPLAY),
                ("DISPLAY", NO_DISPLAY),
                ("XDG_DATA_DIRS", data.to_str().unwrap()),
                ("DBUS_SESSION_BUS_ADDRESS", manager.address()),
            ],
        );
        manager.wait_for_a_subscriber();
        Desk {
            dirs: vec![run, bin, data, home],
            hyprland,
            manager,
            core,
        }
    }

    fn launch(&self, ui: &mut Client) -> (String, String, u32) {
        self.launch_with(ui, json!({"desktop_id": "slow-app.desktop"}))
    }

    fn launch_with(&self, ui: &mut Client, args: Value) -> (String, String, u32) {
        let before = self.manager.scopes().len();
        ui.call("spawn.app", args).unwrap().unwrap();
        let mut row = Value::Null;
        eventually(LONG_WAIT, || {
            row = snap(&self.core.socket(), "launch")
                .as_array()
                .and_then(|rows| rows.last().cloned())
                .unwrap_or_default();
            row["id"].is_string() && self.manager.scopes().len() > before
        });
        let scope = self.manager.scopes()[before].clone();
        assert_eq!(row["pid"], scope.pid);
        (
            row["id"].as_str().unwrap().to_string(),
            scope.unit,
            scope.pid,
        )
    }

    fn cancel(&self, token: &str) {
        self.hyprland.send_events(&[
            format!("hyprskeleton>>released,{token}"),
            format!("hyprskeleton>>cancelled,{token}"),
        ]);
    }

    fn reservations(&self) -> Vec<String> {
        self.hyprland
            .evals()
            .into_iter()
            .filter(|eval| eval.contains("p.reserve("))
            .collect()
    }

    fn launches(&self) -> Vec<Value> {
        snap(&self.core.socket(), "launch")
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        for dir in &self.dirs {
            common::remove_dir_if_present(dir);
        }
    }
}

fn running(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        !stat
            .rsplit_once(") ")
            .is_some_and(|(_, rest)| rest.starts_with('Z'))
    })
}

fn stop(pid: u32) {
    kill_process(Pid::from_raw(pid.cast_signed()).unwrap(), Signal::TERM).unwrap();
}

fn reserve_tail(unit: &str) -> String {
    format!(
        "\"Slow App\", false, \"slow-app\", \"{}\", 150, nil, nil)",
        unit.replace('\\', "\\\\")
    )
}

#[test]
fn a_launch_core_makes_reaches_the_board_through_its_scope_like_any_other() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);

    let (_, unit, pid) = desk.launch(&mut ui);
    assert!(unit.starts_with("app-Hyprland-slow\\x2dapp-"), "{unit}");
    assert!(
        desk.core
            .log()
            .contains(&format!("slow-app.desktop started in {unit}")),
        "{}",
        desk.core.log()
    );
    let reservations = desk.reservations();
    assert_eq!(
        reservations.len(),
        1,
        "one card per launch: {reservations:?}"
    );
    assert!(
        reservations[0].contains("p.reserve(") && reservations[0].contains(&reserve_tail(&unit)),
        "the card is claimed by scope too and waits 150 ms: {reservations:?}"
    );
    stop(pid);
}

#[test]
fn an_open_app_gets_a_card_only_for_an_action_that_opens_a_new_window() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);
    desk.hyprland.open_window_of("slow-app");

    ui.call("spawn.app", json!({"desktop_id": "slow-app.desktop"}))
        .unwrap()
        .unwrap();
    let (token, unit, pid) = desk.launch_with(
        &mut ui,
        json!({"desktop_id": "slow-app.desktop", "action": "new-window"}),
    );
    let scopes = desk.manager.scopes();
    assert_eq!(scopes.len(), 2, "{scopes:?}");
    let rows = desk.launches();
    assert_eq!(rows.len(), 1, "the plain launch has no row: {rows:?}");
    assert_eq!(rows[0]["id"], token.as_str());
    let reservations = desk.reservations();
    assert_eq!(reservations.len(), 1, "{reservations:?}");
    assert!(
        reservations[0].contains(&format!("p.reserve(\"{token}\""))
            && reservations[0].contains(&reserve_tail(&unit)),
        "{reservations:?}"
    );
    stop(scopes[0].pid);
    stop(pid);
}

#[test]
fn a_window_ends_its_launch_and_says_whether_the_card_showed() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);

    let (quick, _, quick_pid) = desk.launch(&mut ui);
    let evals_before = desk.hyprland.evals().len();
    desk.hyprland.send_events(&[
        format!("hyprskeleton>>claimed,{quick},0x80a1b2"),
        format!("hyprskeleton>>released,{quick}"),
    ]);
    eventually(LONG_WAIT, || desk.launches().is_empty());
    eventually(LONG_WAIT, || {
        desk.core.log().contains("Slow App: first window after")
    });
    assert!(
        desk.core.log().contains("ms (no card)"),
        "{}",
        desk.core.log()
    );

    let (slow, _, slow_pid) = desk.launch(&mut ui);
    desk.hyprland.send_events(&[
        format!("hyprskeleton>>reserved,{slow},965,20,935,1040,tiled"),
        "openwindow>>80a1b3,1,slow-app,Slow App".to_string(),
    ]);
    eventually(LONG_WAIT, || desk.launches().is_empty());
    eventually(LONG_WAIT, || desk.core.log().contains("ms (card shown)"));
    let after: Vec<String> = desk.hyprland.evals()[evals_before..]
        .iter()
        .filter(|eval| !eval.contains("p.reserve("))
        .cloned()
        .collect();
    assert_eq!(
        after,
        [format!(
            "eval local p = hl.plugin.mars_hyprskeleton; p.release(\"{slow}\")"
        )],
        "only the launch ended by its window lets the plugin go"
    );
    stop(quick_pid);
    stop(slow_pid);
}

#[test]
fn a_settings_window_core_starts_gets_its_entrys_scope_and_a_card() {
    let desk = Desk::new();
    let mut ctl = desk.core.client(Role::Ctl);

    ctl.call("settings.open", json!({})).unwrap().unwrap();
    let mut rows = Vec::new();
    eventually(LONG_WAIT, || {
        rows = desk.launches();
        !rows.is_empty()
    });
    let scopes = desk.manager.scopes();
    assert_eq!(scopes.len(), 1, "{scopes:?}");
    let scope = &scopes[0];
    assert!(
        scope
            .unit
            .starts_with("app-Hyprland-com.marslinux.settings-"),
        "{}",
        scope.unit
    );
    assert_eq!(scope.slice, "app.slice");
    assert_eq!(rows[0]["desktop_id"], "com.marslinux.settings.desktop");
    assert_eq!(rows[0]["mars"], true);
    assert_eq!(rows[0]["pid"], scope.pid);
    eventually(LONG_WAIT, || !desk.reservations().is_empty());
    assert!(
        desk.reservations()[0].contains(&format!(
            "\"Settings\", true, \"com.marslinux.settings\", \"{}\", 150, nil, nil)",
            scope.unit
        )),
        "{:?}",
        desk.reservations()
    );
    stop(scope.pid);
}

#[test]
fn a_cancelled_launch_stops_its_scope_and_ends() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);

    let (token, unit, pid) = desk.launch(&mut ui);
    assert!(running(pid));
    let evals_before_cancel = desk.hyprland.evals().len();
    assert!(
        desk.hyprland.evals()[0].contains("p.reserve("),
        "{:?}",
        desk.hyprland.evals()
    );
    desk.cancel(&token);
    eventually(LONG_WAIT, || desk.launches().is_empty());
    eventually(LONG_WAIT, || !desk.manager.stops().is_empty());
    assert_eq!(
        desk.manager.stops(),
        [ScopeStop {
            unit,
            mode: "replace".into()
        }]
    );
    eventually(LONG_WAIT, || !running(pid));
    assert_eq!(
        desk.hyprland.evals().len(),
        evals_before_cancel,
        "the plugin let the slot go itself: {:?}",
        desk.hyprland.evals()
    );

    let (token, unit, pid) = desk.launch(&mut ui);
    desk.manager.collect(&unit);
    desk.cancel(&token);
    eventually(LONG_WAIT, || desk.launches().is_empty());
    eventually(LONG_WAIT, || desk.manager.stops().len() == 2);
    assert_eq!(desk.manager.stops()[1].unit, unit);
    assert!(
        !desk.core.log().contains("not stopped"),
        "a scope already gone is not a failure: {}",
        desk.core.log()
    );
    kill_process(Pid::from_raw(pid.cast_signed()).unwrap(), Signal::TERM).unwrap();
}

#[test]
fn a_link_opens_in_its_default_app_with_a_placeholder() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);
    let opened = desk.dirs[3].join("opened");

    ui.call("spawn.open", json!({"uri": LINK}))
        .unwrap()
        .unwrap();
    eventually(LONG_WAIT, || desk.launches().len() == 1 && opened.exists());
    let scope = desk.manager.scopes()[0].clone();
    assert!(
        scope.unit.starts_with("app-Hyprland-slow\\x2dapp-"),
        "{}",
        scope.unit
    );
    let row = &desk.launches()[0];
    assert_eq!(row["desktop_id"], "slow-app.desktop");
    assert_eq!(row["pid"], scope.pid);
    eventually(LONG_WAIT, || {
        fs::read_to_string(&opened).is_ok_and(|text| text.trim() == LINK)
    });
    kill_process(
        Pid::from_raw(scope.pid.cast_signed()).unwrap(),
        Signal::TERM,
    )
    .unwrap();
}

#[test]
fn an_app_another_launcher_started_gets_a_placeholder_that_cancels() {
    let desk = Desk::new();
    let mut elsewhere = Command::new("/usr/bin/sleep").arg("30").spawn().unwrap();
    let pid = elsewhere.id();

    for unit in [
        format!("app-glib-nothing\\x2dinstalled-{pid}.scope"),
        format!("app-ghostty-transient-{pid}.scope"),
    ] {
        desk.manager.start_scope_elsewhere(&unit, pid);
    }
    let unit = format!("app-glib-slow\\x2dapp-{pid}.scope");
    desk.manager.start_scope_elsewhere(&unit, pid);
    let mut rows = Vec::new();
    eventually(LONG_WAIT, || {
        rows = desk.launches();
        !rows.is_empty()
    });
    assert_eq!(rows.len(), 1, "only the installed entry's scope: {rows:?}");
    assert_eq!(rows[0]["pid"], pid);
    assert_eq!(rows[0]["desktop_id"], "slow-app.desktop");

    desk.cancel(rows[0]["id"].as_str().unwrap());
    eventually(LONG_WAIT, || {
        desk.manager.stops().iter().any(|stop| stop.unit == unit)
    });
    elsewhere.wait().unwrap();
    eventually(LONG_WAIT, || desk.launches().is_empty());
}

#[test]
fn a_later_launch_of_an_app_still_waiting_joins_its_card() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);
    let (token, _, own_pid) = desk.launch(&mut ui);
    let mut elsewhere = Command::new("/usr/bin/sleep").arg("30").spawn().unwrap();
    let pid = elsewhere.id();

    let unit = format!("app-glib-slow\\x2dapp-{pid}.scope");
    desk.manager.start_scope_elsewhere(&unit, pid);
    let mut rows = Vec::new();
    eventually(LONG_WAIT, || {
        rows = desk.launches();
        rows.iter().any(|row| row["pid"] == pid)
    });
    assert_eq!(rows.len(), 1, "one card for the app: {rows:?}");
    assert_eq!(rows[0]["id"], token.as_str());
    assert_eq!(desk.reservations().len(), 1, "{:?}", desk.reservations());

    desk.cancel(&token);
    eventually(LONG_WAIT, || {
        desk.manager.stops().iter().any(|stop| stop.unit == unit)
    });
    elsewhere.wait().unwrap();
    eventually(LONG_WAIT, || desk.launches().is_empty());
    stop(own_pid);
}

#[test]
fn a_process_glib_starts_moves_into_its_entrys_scope_and_gets_a_placeholder() {
    let desk = Desk::new();
    let mut ctl = desk.core.client(Role::Ctl);
    let mut started = Command::new("/usr/bin/sleep").arg("30").spawn().unwrap();
    let pid = started.id();
    let entry = desk.dirs[2].join("applications").join("slow-app.desktop");

    ctl.call("spawn.adopt", json!({"pid": pid, "desktop_file": entry}))
        .unwrap()
        .unwrap();
    let scopes = desk.manager.scopes();
    assert_eq!(scopes.len(), 1, "{scopes:?}");
    assert!(
        scopes[0].unit.starts_with("app-Hyprland-slow\\x2dapp-"),
        "{}",
        scopes[0].unit
    );
    assert_eq!(scopes[0].pid, pid);
    assert_eq!(scopes[0].slice, "app-graphical.slice");
    assert_eq!(
        scopes[0].source_path.as_deref(),
        Some(entry.to_str().unwrap())
    );
    eventually(LONG_WAIT, || {
        desk.launches()
            .iter()
            .any(|row| row["pid"] == pid && row["desktop_id"] == "slow-app.desktop")
    });
    eventually(LONG_WAIT, || {
        desk.hyprland
            .evals()
            .iter()
            .any(|eval| eval.contains("p.reserve("))
    });
    assert!(running(pid), "core never runs or stops what it adopts");
    started.kill().unwrap();
    started.wait().unwrap();
}

#[test]
fn an_adoption_core_cant_place_is_refused_and_moves_nothing() {
    let desk = Desk::new();
    let mut ctl = desk.core.client(Role::Ctl);
    let mut started = Command::new("/usr/bin/sleep").arg("30").spawn().unwrap();
    let pid = started.id();
    let unknown = desk.dirs[2].join("applications").join("unknown.desktop");
    let entry = desk.dirs[2].join("applications").join("slow-app.desktop");
    let mut gone = Command::new("/usr/bin/true").spawn().unwrap();
    gone.wait().unwrap();

    for (args, code) in [
        (json!({"pid": gone.id(), "desktop_file": entry}), "failed"),
        (json!({"pid": pid, "desktop_file": unknown}), "not_found"),
        (
            json!({"pid": pid, "desktop_file": "slow-app.desktop"}),
            "bad_request",
        ),
        (json!({"pid": 0, "desktop_file": unknown}), "bad_request"),
        (json!({"desktop_file": unknown}), "bad_request"),
    ] {
        let refused = ctl.call("spawn.adopt", args.clone()).unwrap().unwrap_err();
        assert_eq!(refused.code, code, "{args}: {refused}");
    }
    assert!(desk.manager.scopes().is_empty());
    assert!(desk.launches().is_empty());
    started.kill().unwrap();
    started.wait().unwrap();
}

fn activations_on(application: &FakeApplication, count: usize) -> Vec<AppCall> {
    eventually(LONG_WAIT, || application.calls().len() >= count);
    application.calls()
}

impl Desk {
    fn one_launch(&self) -> Value {
        let mut rows = Vec::new();
        eventually(LONG_WAIT, || {
            rows = self.launches();
            !rows.is_empty()
        });
        assert_eq!(rows.len(), 1, "{rows:?}");
        rows.remove(0)
    }

    fn opened(&self) -> PathBuf {
        self.dirs[3].join("opened")
    }
}

#[test]
fn an_app_on_the_bus_opens_its_new_window_through_the_bus_with_one_card_and_no_scope() {
    let desk = Desk::new();
    let application = FakeApplication::start(desk.manager.address(), ON_THE_BUS, ON_THE_BUS_PATH);
    let mut ui = desk.core.client(Role::Ui);

    ui.call(
        "spawn.app",
        json!({"desktop_id": "org.example.Term.desktop", "action": "new-window", "token": "tok"}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        activations_on(&application, 1),
        [AppCall {
            called: Called::ActivateAction("new-window".into()),
            activation_token: Some("tok".into()),
            startup_id: Some("tok".into()),
        }]
    );
    let row = desk.one_launch();
    assert_eq!(row["desktop_id"], "org.example.Term.desktop");
    assert_eq!(row["pid"], Value::Null);
    eventually(LONG_WAIT, || !desk.reservations().is_empty());
    let reservations = desk.reservations();
    assert_eq!(reservations.len(), 1, "{reservations:?}");
    assert!(
        reservations[0].contains(&format!("p.reserve(\"{}\"", row["id"].as_str().unwrap()))
            && reservations[0]
                .contains("\"Term\", false, \"org.example.term\", nil, 150, nil, nil)"),
        "claimed by class only: {reservations:?}"
    );
    assert!(
        desk.manager.scopes().is_empty(),
        "{:?}",
        desk.manager.scopes()
    );
    assert!(!desk.opened().exists(), "the Exec line never ran");

    desk.hyprland
        .send_events(&["openwindow>>80a1b2,1,org.example.Term,Term".to_string()]);
    eventually(LONG_WAIT, || desk.launches().is_empty());
    assert_eq!(application.calls().len(), 1);
}

#[test]
fn a_plain_launch_brings_back_a_minimized_card_instead_of_starting_the_app_again() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);
    let slow_app = json!({"desktop_id": "slow-app.desktop"});

    let (token, _, pid) = desk.launch(&mut ui);
    desk.hyprland
        .card_is_minimized
        .store(true, Ordering::SeqCst);
    ui.call("spawn.app", slow_app.clone()).unwrap().unwrap();
    assert_eq!(desk.manager.scopes().len(), 1);
    assert!(
        desk.hyprland
            .evals()
            .iter()
            .any(|eval| eval.contains(&format!("bring_back(\"{token}\")"))),
        "{:?}",
        desk.hyprland.evals()
    );

    ui.call("spawn.app", slow_app).unwrap().unwrap();
    assert_eq!(desk.manager.scopes().len(), 2);
    stop(desk.manager.scopes()[1].pid);
    stop(pid);
}

#[test]
fn the_dock_icon_brings_back_a_minimized_card_even_with_another_window_open_elsewhere() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);
    desk.hyprland.open_window_of("slow-app");
    let (_, _, pid) = desk.launch_with(
        &mut ui,
        json!({"desktop_id": "slow-app.desktop", "action": "new-window"}),
    );

    desk.hyprland
        .card_is_minimized
        .store(true, Ordering::SeqCst);
    ui.call("dock.activate", json!({"app": "slow-app"}))
        .unwrap()
        .unwrap();
    assert_eq!(desk.manager.scopes().len(), 1);

    ui.call("dock.activate", json!({"app": "slow-app"}))
        .unwrap()
        .unwrap();
    assert_eq!(desk.manager.scopes().len(), 2);
    stop(desk.manager.scopes()[1].pid);
    stop(pid);
}

#[test]
fn an_icon_let_go_over_the_desktop_opens_the_app_there() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);
    let dragged = json!({"app": "slow-app", "from": [900, 500, 48, 48]});

    let opened = ui.call("dock.open_where_let_go", dragged.clone());
    assert_eq!(opened.unwrap().unwrap(), json!({"opened": false}));
    assert_eq!(desk.manager.scopes().len(), 0);

    *desk.hyprland.let_go_over.lock().unwrap() = RIGHT_HALF.to_string();
    let opened = ui.call("dock.open_where_let_go", dragged);
    assert_eq!(opened.unwrap().unwrap(), json!({"opened": true}));
    eventually(LONG_WAIT, || !desk.reservations().is_empty());
    let reservation = &desk.reservations()[0];
    assert!(reservation.contains(RIGHT_HALF), "{reservation}");
    assert!(reservation.contains("900"), "{reservation}");
    assert_eq!(desk.manager.scopes().len(), 1);
    stop(desk.manager.scopes()[0].pid);
}

#[test]
fn an_open_app_with_no_new_window_action_has_its_window_put_where_the_icon_was_let_go() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);
    desk.hyprland.open_window_of("com.marslinux.settings");
    *desk.hyprland.let_go_over.lock().unwrap() = RIGHT_HALF.to_string();

    let opened = ui.call(
        "dock.open_where_let_go",
        json!({"app": "com.marslinux.settings"}),
    );
    assert_eq!(opened.unwrap().unwrap(), json!({"opened": true}));
    let put = format!("mars_float.put(\"{WINDOW}\", \"{RIGHT_HALF}\")");
    assert!(desk.hyprland.was_asked(&put));
    assert_eq!(desk.manager.scopes().len(), 0);
}

#[test]
fn an_icon_whose_window_cannot_be_put_there_opens_nothing() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);
    desk.hyprland.open_window_of("com.marslinux.settings");
    *desk.hyprland.let_go_over.lock().unwrap() = RIGHT_HALF.to_string();
    desk.hyprland.refuses_to_put.store(true, Ordering::SeqCst);

    let opened = ui.call(
        "dock.open_where_let_go",
        json!({"app": "com.marslinux.settings"}),
    );
    assert_eq!(opened.unwrap().unwrap_err().code, "failed");
}

#[test]
fn an_icon_is_aimed_and_the_dock_hears_when_that_is_called_off() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);
    ui.sub(&["dock.events"]).unwrap().unwrap();

    ui.call("dock.aim", json!({"on": true})).unwrap().unwrap();
    assert!(desk.hyprland.was_asked("float.aim(true)"));
    assert!(ui.call("dock.aim", json!({})).unwrap().is_err());

    desk.hyprland.send_events(&["marsfloat>>aim,off".into()]);
    eventually(LONG_WAIT, || {
        matches!(
            ui.recv_timeout(SHORT_WAIT).unwrap(),
            Some(FromCore::Ev { ev, .. }) if ev == "dock.drag_called_off"
        )
    });
}

#[test]
fn files_open_on_the_bus_and_a_plain_launch_activates_the_app() {
    let desk = Desk::new();
    let application = FakeApplication::start(desk.manager.address(), ON_THE_BUS, ON_THE_BUS_PATH);
    let mut ui = desk.core.client(Role::Ui);

    ui.call(
        "spawn.app",
        json!({"desktop_id": "org.example.Term.desktop", "files": ["/t/a b.txt"]}),
    )
    .unwrap()
    .unwrap();
    ui.call(
        "spawn.app",
        json!({"desktop_id": "org.example.Term.desktop"}),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        activations_on(&application, 2),
        [
            AppCall {
                called: Called::Open(vec!["file:///t/a%20b.txt".into()]),
                activation_token: None,
                startup_id: None,
            },
            AppCall {
                called: Called::Activate,
                activation_token: None,
                startup_id: None,
            },
        ]
    );
    let row = desk.one_launch();
    assert_eq!(row["pid"], Value::Null);
    desk.hyprland
        .send_events(&["openwindow>>80a1b2,1,org.example.Term,Term".to_string()]);
    eventually(LONG_WAIT, || desk.launches().is_empty());
    assert_eq!(
        desk.reservations().len(),
        1,
        "the plain launch joined the open's card: {:?}",
        desk.reservations()
    );
    assert!(desk.manager.scopes().is_empty());
}

#[test]
fn an_app_the_bus_cant_start_runs_its_exec_line_and_its_bus_card_goes() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);

    ui.call(
        "spawn.app",
        json!({"desktop_id": "org.example.Gone.desktop", "files": ["/t/x"]}),
    )
    .unwrap()
    .unwrap();
    eventually(LONG_WAIT, || desk.opened().exists());
    let scopes = desk.manager.scopes();
    assert_eq!(scopes.len(), 1, "{scopes:?}");
    assert!(
        scopes[0].unit.starts_with("app-Hyprland-org.example.Gone-"),
        "{}",
        scopes[0].unit
    );
    eventually(LONG_WAIT, || {
        desk.launches()
            .first()
            .is_some_and(|row| row["pid"] == scopes[0].pid)
    });
    assert_eq!(desk.launches().len(), 1, "{:?}", desk.launches());
    let reservations = desk.reservations();
    assert_eq!(reservations.len(), 2, "{reservations:?}");
    assert!(
        reservations[0].contains(", nil, 150, nil, nil)"),
        "{reservations:?}"
    );
    let bus_token = reservations[0]
        .split("p.reserve(\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_string();
    assert!(
        desk.hyprland
            .evals()
            .iter()
            .any(|eval| eval.ends_with(&format!("p.release(\"{bus_token}\")"))),
        "{:?}",
        desk.hyprland.evals()
    );
    assert!(
        desk.core.log().contains("starting its Exec line instead"),
        "{}",
        desk.core.log()
    );
    stop(scopes[0].pid);
}

#[test]
fn a_flagged_app_with_no_service_and_no_owner_runs_its_exec_line_as_before() {
    let desk = Desk::new();
    let mut ui = desk.core.client(Role::Ui);

    let (_, unit, pid) =
        desk.launch_with(&mut ui, json!({"desktop_id": "org.example.Idle.desktop"}));
    assert!(unit.starts_with("app-Hyprland-org.example.Idle-"), "{unit}");
    assert_eq!(desk.reservations().len(), 1, "{:?}", desk.reservations());
    assert!(
        !desk.core.log().contains("on the session bus"),
        "{}",
        desk.core.log()
    );
    stop(pid);
}
