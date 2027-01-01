use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use serde_json::{Value, json};

use super::activation::bus_launch_of;
use super::chosen_terminal::with_chosen_terminal;
use super::launches::{intent_of_action, launches};
use super::opening::{app_program, link_program};
use super::planning::{SHELL_WITHOUT_ONE, plan, terminal_argv};
use super::request::{Asked, BusLaunch, Launch, Program, Request, ScopeFor, Started};
use crate::mailbox::CmdError;
use crate::modules::handlers::AppOpening;
use crate::util::activatable_app::Activation;
use crate::util::app_scope::{APP_SLICE, Intent};
use crate::util::desktop::{Action, AppIndex, Entry};
use crate::util::icon_rect::IconRect;

const GOLDENS: &str = include_str!("../../../../goldens/spawn.jsonl");
const SHELL: &str = "/bin/zsh";

fn planned(verb: &str, args: &Value) -> Result<Asked, CmdError> {
    plan(verb, args, || Some(SHELL.to_string()))
}

fn request_of(asked: Asked) -> Request {
    let Asked::Start(request) = asked else {
        panic!("{asked:?} opens a URI");
    };
    request
}

fn as_uwsm_ran_it(asked: &Asked) -> Vec<String> {
    let through_uwsm = ["uwsm-app".to_string(), "--".to_string()];
    let request = match asked {
        Asked::Open { uri, .. } => {
            return through_uwsm
                .into_iter()
                .chain(["xdg-open".to_string(), uri.clone()])
                .collect();
        }
        Asked::Start(request) => request,
        Asked::Adopt(adoption) => panic!("{adoption:?} starts nothing"),
    };
    match &request.program {
        Program::Command {
            argv,
            started: Started::AsItIs,
        } => argv.clone(),
        Program::Command { argv, .. } => through_uwsm.into_iter().chain(argv.clone()).collect(),
        Program::Terminal {
            folder, command, ..
        } => through_uwsm
            .into_iter()
            .chain(terminal_argv(folder.as_deref(), command))
            .collect(),
        Program::Entry {
            id, action, files, ..
        } => {
            let id = match action {
                Some(action) => format!("{id}:{action}"),
                None => id.clone(),
            };
            through_uwsm
                .into_iter()
                .chain([id])
                .chain(files.clone())
                .collect()
        }
    }
}

#[test]
fn the_ui_commands_start_what_launch_started_through_uwsm() {
    let mut n = 0;
    for line in GOLDENS.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        if c["case"] == "host env" {
            let removed: Vec<String> = serde_json::from_value(c["removed"].clone()).unwrap();
            assert_eq!(
                removed,
                ["LD_PRELOAD", "PYTHONPATH"],
                "host.main() changed: update child_env()"
            );
            continue;
        }
        if c["uwsm"] == false {
            continue;
        }
        let py = &c["py"];
        assert_eq!(
            (
                py["start_new_session"].clone(),
                py["stdin"].clone(),
                py["stdout"].clone(),
                py["stderr"].clone()
            ),
            (json!(true), json!(true), json!(true), json!(true)),
            "{c}"
        );
        assert_eq!(
            (py["env"].clone(), py["cwd"].clone()),
            (json!(false), Value::Null),
            "{c}"
        );
        let got = planned(c["ui"]["do"].as_str().unwrap(), &c["ui"]["args"]).unwrap();
        assert_eq!(json!(as_uwsm_ran_it(&got)), py["argv"], "{}", c["name"]);
        n += 1;
    }
    assert_eq!(n, 9);
}

#[test]
fn a_command_can_name_its_slice() {
    let request = request_of(
        planned(
            "spawn.cmd",
            &json!({"argv": ["a"], "app": true, "slice": "app-mars\\x2dlaptop.slice"}),
        )
        .unwrap(),
    );
    assert_eq!(
        request.program,
        Program::Command {
            argv: vec!["a".into()],
            started: Started::InScope {
                slice: "app-mars\\x2dlaptop.slice".into()
            },
        }
    );
}

#[test]
fn bad_commands_are_refused_before_anything_runs() {
    for (verb, args) in [
        ("spawn.cmd", json!({})),
        ("spawn.cmd", json!({"argv": []})),
        ("spawn.cmd", json!({"argv": "pavucontrol"})),
        ("spawn.cmd", json!({"argv": ["a", 1]})),
        ("spawn.cmd", json!({"argv": ["a"], "app": "yes"})),
        ("spawn.cmd", json!({"argv": ["a"], "cwd": "relative/dir"})),
        ("spawn.cmd", json!({"argv": ["a"], "folder": "/tmp"})),
        ("spawn.cmd", json!({"argv": ["a"], "slice": "x.slice"})),
        (
            "spawn.cmd",
            json!({"argv": ["a"], "app": true, "slice": "x"}),
        ),
        (
            "spawn.cmd",
            json!({"argv": [], "terminal": true, "folder": "tmp"}),
        ),
        ("spawn.open", json!({})),
        ("spawn.open", json!({"uri": ""})),
        ("spawn.app", json!({"desktop_id": 3})),
        (
            "spawn.app",
            json!({"desktop_id": "a.desktop", "files": "/t/a"}),
        ),
        (
            "spawn.app",
            json!({"desktop_id": "a.desktop", "files": ["-rf"]}),
        ),
    ] {
        assert_eq!(
            planned(verb, &args).unwrap_err().code,
            "bad_request",
            "{verb} {args}"
        );
    }
    assert_eq!(
        planned("spawn.fork", &json!({})).unwrap_err().code,
        "unknown"
    );
    let t = planned(
        "spawn.cmd",
        &json!({"argv": ["x"], "cwd": "/tmp", "token": "abc"}),
    )
    .unwrap();
    assert_eq!(
        t,
        Asked::Start(Request {
            program: Program::Command {
                argv: vec!["x".into()],
                started: Started::AsItIs,
            },
            cwd: Some("/tmp".into()),
            token: Some("abc".into()),
            from: None,
            place: None,
        })
    );
}

#[test]
fn an_icon_that_isnt_four_numbers_is_refused() {
    for from in [json!([1, 2, 3]), json!("1,2,3,4")] {
        let args = json!({"desktop_id": "a.desktop", "from": from});
        assert_eq!(
            planned("spawn.app", &args).unwrap_err().code,
            "bad_request",
            "{args}"
        );
    }
}

#[test]
fn an_open_keeps_its_uri_and_token_until_the_default_app_is_known() {
    assert_eq!(
        planned(
            "spawn.open",
            &json!({"uri": "https://example.org/", "token": "abc"})
        )
        .unwrap(),
        Asked::Open {
            uri: "https://example.org/".into(),
            token: Some("abc".into()),
            offer: true,
        }
    );
    assert_eq!(
        planned(
            "spawn.open",
            &json!({"uri": "/t/a.docx", "without_offer": true})
        )
        .unwrap(),
        Asked::Open {
            uri: "/t/a.docx".into(),
            token: None,
            offer: false,
        }
    );
}

#[test]
fn an_app_opening_becomes_an_entry_and_a_link_goes_to_the_xdg_open_past_the_shim() {
    let opening = AppOpening {
        app: "zen.desktop".into(),
        argument: "https://example.org/".into(),
    };
    assert_eq!(
        app_program(opening),
        Program::Entry {
            id: "zen.desktop".into(),
            action: None,
            parameter: None,
            files: vec!["https://example.org/".into()],
        }
    );
    assert_eq!(
        link_program("weird:thing".into(), || Some("/bin/xdg-open".into())).unwrap(),
        Program::Command {
            argv: vec!["/bin/xdg-open".into(), "weird:thing".into()],
            started: Started::PastShims,
        }
    );
    assert_eq!(
        link_program("weird:thing".into(), || None)
            .unwrap_err()
            .code,
        "failed"
    );
}

fn launched(verb: &str, args: &Value, apps: &AppIndex) -> Result<Vec<Launch>, CmdError> {
    launches(request_of(planned(verb, args)?), apps)
}

#[test]
fn a_command_as_an_app_gets_a_scope_named_after_its_program() {
    let started = launched(
        "spawn.cmd",
        &json!({"argv": ["/usr/bin/pavucontrol", "-t", "3"], "app": true}),
        &AppIndex::default(),
    )
    .unwrap();
    assert_eq!(
        started,
        [Launch {
            argv: vec!["/usr/bin/pavucontrol".into(), "-t".into(), "3".into()],
            cwd: None,
            token: None,
            scope: Some(ScopeFor {
                app: "pavucontrol".into(),
                slice: APP_SLICE.into(),
                description: "pavucontrol".into(),
                source_path: None,
            }),
            intent: None,
            past_shims: false,
        }]
    );
    let terminal = launched(
        "spawn.cmd",
        &json!({"argv": [], "terminal": true}),
        &AppIndex::default(),
    )
    .unwrap();
    assert_eq!(terminal[0].argv, ["xdg-terminal-exec"]);
    assert_eq!(terminal[0].scope.as_ref().unwrap().app, "xdg-terminal-exec");
    let project = launched(
        "spawn.cmd",
        &json!({"argv": [], "terminal": true, "folder": "/tmp/project"}),
        &AppIndex::default(),
    )
    .unwrap();
    assert_eq!(
        project[0].argv,
        ["xdg-terminal-exec", "--dir=/tmp/project", "-e", SHELL]
    );
    assert_eq!(project[0].cwd.as_deref(), Some(Path::new("/tmp/project")));
    let shell_unknown = plan(
        "spawn.cmd",
        &json!({"argv": [], "terminal": true, "folder": "/tmp/project"}),
        || None,
    )
    .unwrap();
    assert_eq!(
        as_uwsm_ran_it(&shell_unknown)[2..],
        [
            "xdg-terminal-exec",
            "--dir=/tmp/project",
            "-e",
            SHELL_WITHOUT_ONE
        ]
    );
    let plain = launched("spawn.cmd", &json!({"argv": ["x"]}), &AppIndex::default()).unwrap();
    assert_eq!(plain[0].scope, None);
}

fn installed() -> AppIndex {
    let editor = Entry {
        id: "org.gnome.TextEditor.desktop".into(),
        name: "Text Editor".into(),
        generic_name: "Editor".into(),
        exec: "gnome-text-editor %U".into(),
        file: "/usr/share/applications/org.gnome.TextEditor.desktop".into(),
        actions: vec![Action {
            id: "new-window".into(),
            label: "New Window".into(),
            exec: "gnome-text-editor --new-window".into(),
        }],
        ..Entry::default()
    };
    let viewer = Entry {
        id: "viewer.desktop".into(),
        name: "Viewer".into(),
        exec: "viewer %f".into(),
        working_dir: Some("/srv/pictures".into()),
        ..Entry::default()
    };
    let top = Entry {
        id: "btop.desktop".into(),
        name: "btop++".into(),
        generic_name: "btop++".into(),
        exec: "btop".into(),
        terminal: true,
        ..Entry::default()
    };
    AppIndex::of(&[editor, viewer, top])
}

#[test]
fn an_app_starts_its_expanded_exec_line_in_a_scope_named_after_its_entry() {
    let started = launched(
            "spawn.app",
            &json!({"desktop_id": "org.gnome.TextEditor.desktop", "files": ["/t/a b.txt"], "token": "tok"}),
            &installed(),
        )
        .unwrap();
    assert_eq!(
        started,
        [Launch {
            argv: vec!["gnome-text-editor".into(), "file:///t/a%20b.txt".into()],
            cwd: None,
            token: Some("tok".into()),
            scope: Some(ScopeFor {
                app: "org.gnome.TextEditor".into(),
                slice: APP_SLICE.into(),
                description: "Text Editor - Editor".into(),
                source_path: Some("/usr/share/applications/org.gnome.TextEditor.desktop".into()),
            }),
            intent: None,
            past_shims: false,
        }]
    );
    let action = launched(
        "spawn.app",
        &json!({"desktop_id": "org.gnome.TextEditor.desktop", "action": "new-window"}),
        &installed(),
    )
    .unwrap();
    assert_eq!(action[0].argv, ["gnome-text-editor", "--new-window"]);
    assert_eq!(
        action[0].scope.as_ref().unwrap().app,
        "org.gnome.TextEditor"
    );
    assert_eq!(action[0].intent, Some(Intent::NewWindow));
}

#[test]
fn only_an_action_named_new_something_window_asks_for_a_new_window() {
    for action in [
        "new-window",
        "new-private-window",
        "new-blank-window",
        "new-empty-window",
    ] {
        assert_eq!(
            intent_of_action(Some(action)),
            Some(Intent::NewWindow),
            "{action}"
        );
    }
    for action in [
        None,
        Some("new-tab"),
        Some("open-window"),
        Some("newwindow"),
        Some("new-window-x"),
        Some("New-Window"),
    ] {
        assert_eq!(intent_of_action(action), None, "{action:?}");
    }
}

#[test]
fn one_file_apps_start_once_per_file_in_their_own_folder() {
    let started = launched(
        "spawn.app",
        &json!({"desktop_id": "viewer.desktop", "files": ["/a.png", "/b.png"]}),
        &installed(),
    )
    .unwrap();
    let argvs: Vec<&[String]> = started.iter().map(|launch| &launch.argv[..]).collect();
    assert_eq!(argvs, [["viewer", "/a.png"], ["viewer", "/b.png"]]);
    assert!(
        started
            .iter()
            .all(|launch| launch.cwd.as_deref() == Some(Path::new("/srv/pictures")))
    );
    let asked = |desktop_id: &str| {
        launched(
            "spawn.app",
            &json!({"desktop_id": desktop_id, "cwd": "/tmp"}),
            &installed(),
        )
        .unwrap()
        .remove(0)
        .cwd
    };
    assert_eq!(asked("viewer.desktop"), Some("/srv/pictures".into()));
    assert_eq!(asked("btop.desktop"), Some("/tmp".into()));
}

#[test]
fn the_chosen_terminal_starts_alone_as_its_entry_and_names_the_scope_of_a_command() {
    let chosen = || Some(("foot.desktop".to_string(), Some("new-window".to_string())));
    let alone = request_of(planned("spawn.cmd", &json!({"argv": [], "terminal": true})).unwrap());
    assert_eq!(
        with_chosen_terminal(alone, chosen()).program,
        Program::Entry {
            id: "foot.desktop".into(),
            action: Some("new-window".into()),
            parameter: None,
            files: Vec::new(),
        }
    );
    let btop =
        request_of(planned("spawn.cmd", &json!({"argv": ["btop"], "terminal": true})).unwrap());
    assert_eq!(
        with_chosen_terminal(btop.clone(), chosen()).program,
        Program::Terminal {
            folder: None,
            command: vec!["btop".into()],
            chosen: Some("foot.desktop".into()),
        }
    );
    assert_eq!(with_chosen_terminal(btop.clone(), None), btop);
    let app = request_of(planned("spawn.app", &json!({"desktop_id": "a.desktop"})).unwrap());
    assert_eq!(with_chosen_terminal(app.clone(), chosen()), app);
}

#[test]
fn a_terminal_starts_in_a_folder_of_any_name() {
    let in_folder = |folder: &str| {
        launched(
            "spawn.cmd",
            &json!({"argv": [], "terminal": true, "folder": folder}),
            &AppIndex::default(),
        )
        .unwrap()
        .remove(0)
    };
    for folder in ["/t/two words", "/t/-e", "/t/$(reboot); 'x'", "/t/a=b"] {
        let launch = in_folder(folder);
        let named = format!("--dir={folder}");
        assert_eq!(
            launch.argv,
            ["xdg-terminal-exec", named.as_str(), "-e", SHELL]
        );
        assert_eq!(launch.cwd.as_deref(), Some(Path::new(folder)));
    }
    for (folder, bytes) in [
        ("/t/two\nlines", &b"/t/two\nlines"[..]),
        ("/t/equals=", &b"/t/equals="[..]),
        ("\0/t/caf%E9 5%25", &b"/t/caf\xe9 5%"[..]),
    ] {
        let launch = in_folder(folder);
        assert_eq!(
            launch.argv,
            ["xdg-terminal-exec", "-e", SHELL],
            "{folder:?}"
        );
        assert_eq!(
            launch.cwd.as_deref(),
            Some(Path::new(OsStr::from_bytes(bytes)))
        );
    }
    for folder in ["t/project", "", "\0t/caf%E9"] {
        let args = json!({"argv": [], "terminal": true, "folder": folder});
        assert_eq!(
            planned("spawn.cmd", &args).unwrap_err().code,
            "bad_request",
            "{folder:?}"
        );
    }
}

#[test]
fn a_terminal_app_runs_inside_the_terminal() {
    let started = launched(
        "spawn.app",
        &json!({"desktop_id": "btop.desktop"}),
        &installed(),
    )
    .unwrap();
    assert_eq!(started[0].argv, ["xdg-terminal-exec", "-e", "btop"]);
    let scope = started[0].scope.as_ref().unwrap();
    assert_eq!(
        (scope.app.as_str(), scope.description.as_str()),
        ("btop", "btop++")
    );
}

fn bus_launch_for(args: &Value) -> Option<BusLaunch> {
    let term = Entry {
        id: "org.example.Term.desktop".into(),
        name: "Term".into(),
        exec: "term".into(),
        dbus_activatable: true,
        actions: vec![Action {
            id: "new-window".into(),
            label: "New Window".into(),
            exec: "term --new-window".into(),
        }],
        ..Entry::default()
    };
    let mut apps = installed().entries().to_vec();
    apps.push(term);
    bus_launch_of(
        &request_of(planned("spawn.app", args).unwrap()),
        &AppIndex::of(&apps),
    )
}

#[test]
fn only_a_dbus_activatable_entry_starts_on_the_bus_and_its_action_keeps_its_intent() {
    let launch =
        bus_launch_for(&json!({"desktop_id": "org.example.Term.desktop", "action": "new-window"}))
            .unwrap();
    assert_eq!(launch.desktop_id, "org.example.Term.desktop");
    assert_eq!(
        launch.activation,
        Activation::Action {
            name: "new-window".into(),
            parameter: None
        }
    );
    assert_eq!(launch.intent, Some(Intent::NewWindow));
    let with_parameter = bus_launch_for(&json!({
        "desktop_id": "org.example.Term.desktop",
        "action": "new-window",
        "parameter": "2+2",
    }))
    .unwrap();
    assert_eq!(
        with_parameter.activation,
        Activation::Action {
            name: "new-window".into(),
            parameter: Some("2+2".into())
        }
    );
    let plain = bus_launch_for(&json!({"desktop_id": "org.example.Term.desktop"})).unwrap();
    assert_eq!((plain.activation, plain.intent), (Activation::Plain, None));
    for args in [
        json!({"desktop_id": "org.gnome.TextEditor.desktop", "action": "new-window"}),
        json!({"desktop_id": "org.example.Term.desktop", "action": "print"}),
        json!({"desktop_id": "org.example.Term.desktop", "action": "new-window", "files": ["/a"]}),
        json!({"desktop_id": "nothing.desktop"}),
    ] {
        assert_eq!(bus_launch_for(&args), None, "{args}");
    }
}

#[test]
fn the_icon_an_app_is_launched_from_reaches_the_launch_and_the_bus() {
    let icon = Some(IconRect {
        x: 900,
        y: 1030,
        w: 48,
        h: 48,
    });
    let docked = json!({"desktop_id": "org.example.Term.desktop", "from": [900, 1030.2, 48, 48]});
    assert_eq!(
        request_of(planned("spawn.app", &docked).unwrap()).from,
        icon
    );
    assert_eq!(bus_launch_for(&docked).unwrap().from, icon);
    let plain = json!({"desktop_id": "org.example.Term.desktop", "from": null});
    assert_eq!(request_of(planned("spawn.app", &plain).unwrap()).from, None);
    assert_eq!(bus_launch_for(&plain).unwrap().from, None);
}

#[test]
fn the_place_an_app_was_let_go_over_reaches_the_launch_and_the_bus() {
    let place = "left 9,9,947,1062 1";
    let let_go = json!({"desktop_id": "org.example.Term.desktop", "place": place});
    assert_eq!(
        request_of(planned("spawn.app", &let_go).unwrap())
            .place
            .as_deref(),
        Some(place)
    );
    assert_eq!(
        bus_launch_for(&let_go).unwrap().place.as_deref(),
        Some(place)
    );
    let plain = json!({"desktop_id": "org.example.Term.desktop", "place": ""});
    assert_eq!(
        request_of(planned("spawn.app", &plain).unwrap()).place,
        None
    );
}

#[test]
fn what_an_entry_cant_start_is_refused() {
    let code = |args: Value| launched("spawn.app", &args, &installed()).unwrap_err().code;
    assert_eq!(code(json!({"desktop_id": "nothing.desktop"})), "not_found");
    assert_eq!(
        code(json!({"desktop_id": "viewer.desktop", "action": "print"})),
        "not_found"
    );
    assert_eq!(
        code(json!({"desktop_id": "btop.desktop", "files": ["/a"]})),
        "failed"
    );
    assert_eq!(
        code(json!({"desktop_id": "btop.desktop", "parameter": "2+2"})),
        "bad_request"
    );
}
