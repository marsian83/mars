use serde_json::{Value, json};

use super::registry::{KEPT, registry_of};
use super::rows::Binding;
use super::*;
use crate::modules::hypr::shortcuts::store::{Mine, Run};

fn bind(modmask: i64, key: &str, keycode: i64, description: &str) -> Value {
    json!({"modmask": modmask, "key": key, "keycode": keycode,
               "has_description": true, "description": description})
}

fn rows(groups: &[Group]) -> Vec<(String, String, Vec<Vec<String>>)> {
    groups
        .iter()
        .flat_map(|g| {
            g.bindings
                .iter()
                .map(|b| (g.name.clone(), b.description.clone(), b.combos.clone()))
        })
        .collect()
}

fn caps(caps: &[&str]) -> Vec<String> {
    caps.iter().map(ToString::to_string).collect()
}

fn grouped(binds: &Value, groups: &str) -> Vec<Group> {
    super::groups(&registry_of(binds, groups), &Mine::default())
}

fn line(fields: [&str; 7]) -> String {
    let [keys, group, description, id, state, defaults, family] = fields;
    format!("{keys}\t{group}\t\t{description}\t{id}\t{state}\t{defaults}\t{family}\t")
}

fn kept(fields: [&str; 7]) -> String {
    format!("{}{KEPT}", line(fields))
}

fn row<'g>(groups: &'g [Group], id: &str) -> &'g Binding {
    groups
        .iter()
        .flat_map(|g| &g.bindings)
        .find(|b| b.id.as_deref() == Some(id))
        .expect("a row with that id")
}

fn undescribed(modmask: i64, key: &str) -> Value {
    json!({"modmask": modmask, "key": key, "keycode": 0, "has_description": false,
               "description": "", "dispatcher": "HL.Dispatcher(exec_cmd)"})
}

#[test]
fn a_row_of_numbered_keys_folds_into_one() {
    let mut binds = vec![];
    let mut groups = vec![];
    for n in 1..=10 {
        let code = if n == 1 { 19 } else { n + 8 };
        binds.push(bind(64, "", code, &format!("Go to workspace {n}")));
        binds.push(bind(65, "", code, &format!("Move window to workspace {n}")));
        groups.push(format!("SUPER+code:{code}\tWorkspaces"));
        groups.push(format!("SUPER+SHIFT+code:{code}\tWorkspaces"));
    }
    let found = rows(&grouped(&Value::from(binds), &groups.join("\n")));
    assert_eq!(
        found,
        vec![
            (
                "Workspaces".into(),
                "Go to workspace".into(),
                vec![caps(&["Super", "0…9"])]
            ),
            (
                "Workspaces".into(),
                "Move window to workspace".into(),
                vec![caps(&["Super", "Shift", "0…9"])]
            ),
        ]
    );
}

#[test]
fn arrows_are_spelled_out() {
    let binds = json!([
        bind(64, "LEFT", 0, "Move focus left"),
        bind(64, "DOWN", 0, "Move focus down"),
        bind(64, "UP", 0, "Move focus up"),
        bind(64, "RIGHT", 0, "Move focus right"),
    ]);
    let groups =
        "SUPER+left\tWindows\nSUPER+down\tWindows\nSUPER+up\tWindows\nSUPER+right\tWindows";
    let found = rows(&grouped(&binds, groups));
    assert_eq!(
        found,
        vec![(
            "Windows".into(),
            "Move focus".into(),
            vec![caps(&["Super", "← ↓ ↑ →"])]
        )]
    );
}

#[test]
fn named_keys_stay_apart() {
    let binds = json!([
        bind(0, "XF86AudioRaiseVolume", 0, "Volume up"),
        bind(0, "XF86AudioLowerVolume", 0, "Volume down"),
    ]);
    let found = rows(&grouped(&binds, ""));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].1, "Volume up");
}

#[test]
fn one_description_gathers_its_combos() {
    let binds = json!([
        bind(64, "", 20, "Expand window left"),
        bind(72, "", 20, "Expand window left"),
        bind(64, "", 20, "Expand window left"),
    ]);
    let found = rows(&grouped(&binds, ""));
    assert_eq!(
        found,
        vec![(
            "Other".into(),
            "Expand window left".into(),
            vec![caps(&["Super", "-"]), caps(&["Super", "Alt", "-"])]
        )]
    );
}

#[test]
fn a_folded_row_shows_its_first_binds_demo() {
    let binds = json!([
        bind(64, "LEFT", 0, "Move focus left"),
        bind(64, "RIGHT", 0, "Move focus right"),
        bind(64, "W", 0, "Close window"),
    ]);
    let groups = "SUPER+left\tWindows\tfocus\nSUPER+right\tWindows\tfocus-right\nSUPER+w\tWindows";
    let found = grouped(&binds, groups);
    let demos: Vec<&str> = found[0].bindings.iter().map(|b| b.demo.as_str()).collect();
    assert_eq!(demos, vec!["focus", ""]);
    assert_eq!(found[0].bindings[0].description, "Move focus");
}

#[test]
fn a_gesture_line_is_a_row_after_the_keys() {
    let binds = json!([bind(64, "W", 0, "Close window")]);
    let groups = "SUPER+w\tTouchpad\tclose\n\
                      SUPER+gesture:3:up\tTouchpad\tswipe-fullscreen\tFull screen\n\
                      gesture:4:down\tTouchpad\tswipe-screenshot";
    let found = grouped(&binds, groups);
    assert_eq!(
        rows(&found),
        vec![
            (
                "Touchpad".into(),
                "Close window".into(),
                vec![caps(&["Super", "W"])]
            ),
            (
                "Touchpad".into(),
                "Full screen".into(),
                vec![caps(&["Super", "3 fingers", "↑"])]
            ),
        ]
    );
    assert_eq!(found[0].bindings[1].demo, "swipe-fullscreen");
}

#[test]
fn undescribed_and_released_binds_are_left_out() {
    let binds = json!([
        {"modmask": 0, "key": "F24", "has_description": false, "description": ""},
        {"modmask": 0, "key": "F24", "release": true, "has_description": true, "description": "x"},
    ]);
    assert!(grouped(&binds, "").is_empty());
}

fn rows_in_file_order() -> Vec<Group> {
    let binds = json!([
        bind(64, "T", 0, "Terminal"),
        bind(64, "X", 0, "Pick colour"),
        bind(64, "RETURN", 0, "Terminal"),
        bind(64, "Q", 0, "Close window"),
    ]);
    let groups = [
        line([
            "SUPER+q",
            "Windows",
            "Close window",
            "window.close",
            "changed",
            "SUPER+w",
            "",
        ]),
        "SUPER+x\tWindows".to_string(),
        line([
            "SUPER+return",
            "Apps",
            "Terminal",
            "app.terminal",
            "default",
            "SUPER+return",
            "",
        ]),
        line([
            "SUPER+t",
            "Apps",
            "Terminal",
            "app.terminal",
            "default",
            "SUPER+t",
            "",
        ]),
    ]
    .join("\n");
    grouped(&binds, &groups)
}

#[test]
fn id_rows_follow_the_groups_file_order() {
    let found = rows_in_file_order();
    assert_eq!(
        rows(&found),
        vec![
            (
                "Windows".into(),
                "Close window".into(),
                vec![caps(&["Super", "Q"])]
            ),
            (
                "Windows".into(),
                "Pick colour".into(),
                vec![caps(&["Super", "X"])]
            ),
            (
                "Apps".into(),
                "Terminal".into(),
                vec![caps(&["Super", "Enter"]), caps(&["Super", "T"])]
            ),
        ]
    );
}

#[test]
fn an_id_row_carries_its_keys_defaults_and_state() {
    let found = rows_in_file_order();
    let close = row(&found, "window.close");
    assert_eq!(close.keys, vec!["SUPER+q"]);
    assert_eq!(close.defaults, vec![caps(&["Super", "W"])]);
    assert_eq!(close.state, State::Changed);
    assert!(close.editable);
    assert_eq!(
        row(&found, "app.terminal").keys,
        vec!["SUPER+return", "SUPER+t"]
    );
}

#[test]
fn an_off_row_has_no_keys_and_shows_its_defaults() {
    let groups = line([
        "",
        "Shell",
        "Night light",
        "shell.night-light",
        "off",
        "SUPER+n",
        "",
    ]);
    let found = grouped(&json!([]), &groups);
    let off = row(&found, "shell.night-light");
    assert!(off.combos.is_empty());
    assert!(off.keys.is_empty());
    assert_eq!(off.defaults, vec![caps(&["Super", "N"])]);
    assert_eq!(off.state, State::Off);
    assert_eq!(off.description, "Night light");
}

#[test]
fn a_taken_row_names_who_holds_its_default() {
    let binds = json!([bind(64, "M", 0, "Spotify"), undescribed(64, "Z")]);
    let groups = [
        line(["", "Apps", "Music", "app.music", "taken", "SUPER+m", ""]),
        line(["", "Apps", "Zoom", "app.zoom", "taken", "SUPER+z", ""]),
        line([
            "SUPER+m",
            "Your shortcuts",
            "Spotify",
            "mine.1",
            "added",
            "",
            "",
        ]),
    ]
    .join("\n");
    let mut mine = Mine::default();
    mine.add(
        "Spotify".into(),
        vec!["SUPER+m".into()],
        Run::App("spotify".into()),
    );
    let found = super::groups(&registry_of(&binds, &groups), &mine);
    assert_eq!(
        row(&found, "app.music").taken_by.as_deref(),
        Some("Spotify")
    );
    assert_eq!(
        row(&found, "app.zoom").taken_by.as_deref(),
        Some("HL.Dispatcher(exec_cmd)")
    );
    let added = row(&found, "mine.1");
    assert_eq!(added.state, State::Added);
    assert!(added.editable);
    assert_eq!(
        serde_json::to_value(&added.added).expect("serializable"),
        json!({"name": "Spotify", "app": "spotify"})
    );
}

#[test]
fn a_family_folds_by_its_id() {
    let mut binds = vec![];
    let mut groups = vec![];
    for code in 10..=19 {
        let digit = (code - 9) % 10;
        binds.push(bind(12, "", code, "Go to workspace"));
        groups.push(line([
            &format!("CTRL+ALT+code:{code}"),
            "Workspaces",
            &format!("Go to workspace {digit}"),
            &format!("workspace.go/{digit}"),
            "changed",
            &format!("SUPER+code:{code}"),
            "workspace.go",
        ]));
    }
    let found = grouped(&Value::from(binds), &groups.join("\n"));
    assert_eq!(found[0].bindings.len(), 1);
    let go = row(&found, "workspace.go");
    assert_eq!(go.description, "Go to workspace");
    assert_eq!(go.combos, vec![caps(&["Ctrl", "Alt", "1…0"])]);
    assert_eq!(go.defaults, vec![caps(&["Super", "1…0"])]);
    assert_eq!(go.family.as_deref(), Some("1…0"));
    assert_eq!(go.family_modifiers.as_deref(), Some("CTRL+ALT"));
    assert_eq!(go.keys.len(), 10);
    assert!(go.editable);
}

#[test]
fn kept_pointer_and_gesture_rows_are_not_editable() {
    let groups = [
        kept([
            "SUPER+SHIFT+r",
            "Shell",
            "Apply updates",
            "shell.apply-updates",
            "default",
            "SUPER+SHIFT+r",
            "",
        ]),
        kept([
            "SUPER+SHIFT+code:201",
            "Shell",
            "Dictate",
            "dictation.hold",
            "default",
            "SUPER+SHIFT+code:201",
            "",
        ]),
        line([
            "SUPER+mouse:272",
            "Windows",
            "Move window",
            "window.drag-move",
            "default",
            "SUPER+mouse:272",
            "",
        ]),
        line([
            "gesture:3:horizontal",
            "Touchpad",
            "Switch workspace",
            "touchpad.switch-workspace",
            "default",
            "gesture:3:horizontal",
            "",
        ]),
    ]
    .join("\n");
    let found = grouped(&json!([]), &groups);
    for id in [
        "shell.apply-updates",
        "dictation.hold",
        "window.drag-move",
        "touchpad.switch-workspace",
    ] {
        assert!(!row(&found, id).editable, "{id}");
    }
    assert_eq!(
        row(&found, "touchpad.switch-workspace").combos,
        vec![caps(&["3 fingers", "← →"])]
    );
    assert_eq!(
        row(&found, "window.drag-move").combos,
        vec![caps(&["Super", "Left drag"])]
    );
}

#[test]
fn only_the_groups_file_marks_a_shortcut_kept() {
    let fields = [
        "SUPER+SHIFT+r",
        "Shell",
        "Apply updates",
        "shell.apply-updates",
        "default",
        "SUPER+SHIFT+r",
        "",
    ];
    let marked = registry_of(&json!([]), &kept(fields));
    assert!(marked.shortcuts[0].kept);
    let unmarked = registry_of(&json!([]), &line(fields));
    assert!(!unmarked.shortcuts[0].kept);
    let found = grouped(&json!([]), &line(fields));
    assert!(row(&found, "shell.apply-updates").editable);
}

#[test]
fn others_are_every_live_bind_without_an_id() {
    let binds = json!([
        bind(64, "Q", 0, "Close window"),
        bind(64, "X", 0, "Pick colour"),
        undescribed(0, "F24"),
    ]);
    let groups = line([
        "SUPER+q",
        "Windows",
        "Close window",
        "window.close",
        "default",
        "SUPER+q",
        "",
    ]);
    let registry = registry_of(&binds, &groups);
    assert_eq!(
        registry.others,
        vec![
            ("SUPER+x".to_string(), "Pick colour".to_string()),
            ("f24".to_string(), "HL.Dispatcher(exec_cmd)".to_string()),
        ]
    );
    let ids: Vec<Option<&str>> = registry.shortcuts.iter().map(|s| s.id.as_deref()).collect();
    assert_eq!(ids, vec![Some("window.close"), None]);
}

#[test]
fn a_line_with_an_unknown_state_is_left_out() {
    let groups = line([
        "SUPER+q",
        "Windows",
        "Close window",
        "window.close",
        "lost",
        "SUPER+q",
        "",
    ]);
    assert!(registry_of(&json!([]), &groups).shortcuts.is_empty());
}
