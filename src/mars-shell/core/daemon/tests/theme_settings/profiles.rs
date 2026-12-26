use std::fs;
use std::path::{Path, PathBuf};

use mars_core_proto::{Role, ToCore};
use serde_json::{Value, json};

use super::common::files::Watcher;
use super::common::{Core, SHORT_WAIT, eventually, snap};
use super::{Home, scheme_and_trying, text_size};

fn profile_picker(core: &Core, path: Option<&Path>) -> Result<Value, String> {
    let mut ui = Watcher::new(core, Role::Ui);
    ui.follow("prompts");
    let mut app = core.client(Role::Ctl);
    let id = "profile".to_string();
    app.send(&ToCore::Cmd {
        id: Some(id.clone()),
        verb: "theme.profile_import".into(),
        args: json!({}),
    })
    .unwrap();
    let rows = ui.until("prompts", SHORT_WAIT, |rows| {
        rows.as_array().is_some_and(|rows| !rows.is_empty())
    });
    let row = &rows[0];
    assert_eq!(row["kind"], "files.pick");
    assert_eq!(row["filters"][0]["name"], "Mars profiles");
    let (verb, answer) = match path {
        Some(file) => ("prompt.answer", json!({"id": row["id"], "paths": [file]})),
        None => ("prompt.cancel", json!({"id": row["id"]})),
    };
    ui.client.call(verb, answer).unwrap().unwrap();
    app.reply(&id).unwrap().map_err(|error| error.code)
}

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\nprofile-picture";

fn initial_settings(home: &Home) -> PathBuf {
    let file = home.path(".config/mars/settings.toml");
    let picture = home.path("wall.png");
    fs::write(&picture, PICTURE).unwrap();
    fs::write(
        file,
        format!(
            r#"
[theme]
scheme="catppuccin-latte"
accent="flamingo"
[wallpaper]
file="{}"
darken=16
blur=3
[fonts]
size=1.3
[pointer]
theme="bibata-modern"
colour="classic"
size=48
[private]
key="not exported"
"#,
            picture.display()
        ),
    )
    .unwrap();
    picture
}

fn exported_look(home: &Home, name: &Value) -> PathBuf {
    let picture = initial_settings(home);
    let core = home.core_over("theme,fonts,files,settings", &home.real_prefix());
    let mut client = core.client(Role::Ctl);
    let socket = core.socket();
    assert_eq!(snap(&socket, "theme")["scheme"], "catppuccin-latte");
    client
        .call("theme.profile_save", name.clone())
        .unwrap()
        .unwrap();
    assert_eq!(
        client
            .call("theme.profile_save", name.clone())
            .unwrap()
            .unwrap_err()
            .code,
        "exists"
    );
    let export = client
        .call("theme.profile_export", name.clone())
        .unwrap()
        .unwrap();
    let path = Path::new(export["path"].as_str().unwrap());
    let bytes = fs::read(path).unwrap();
    assert!(bytes.ends_with(PICTURE));
    let header = String::from_utf8_lossy(&bytes);
    assert!(!header.contains("not exported"));
    assert!(!header.contains(home.root.to_str().unwrap()));
    assert_eq!(
        client
            .call("theme.profile_export", name.clone())
            .unwrap()
            .unwrap_err()
            .code,
        "exists"
    );
    client
        .call("theme.profile_delete", name.clone())
        .unwrap()
        .unwrap();
    assert_eq!(
        client.call("theme.profiles", json!({})).unwrap().unwrap()["profiles"],
        json!([])
    );
    fs::remove_file(picture).unwrap();
    path.to_owned()
}

#[test]
fn saved_profiles_keep_an_independent_picture_and_use_the_shared_trial() {
    let home = Home::new("profiles");
    let name = json!({"name":"Morning café"});
    let path = exported_look(&home, &name);
    let after =
        "[theme]\nscheme=\"mars\"\nschedule=\"off\"\nnight=\"nord\"\n[private]\nkey=\"keep\"\n";
    fs::write(home.path(".config/mars/settings.toml"), after).unwrap();
    let core = home.core_over("theme,fonts,files,settings", &home.real_prefix());
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    assert_eq!(profile_picker(&core, None).unwrap(), json!({}));
    assert_eq!(profile_picker(&core, Some(&path)).unwrap(), name);
    let listed = client.call("theme.profiles", json!({})).unwrap().unwrap();
    assert_eq!(listed["profiles"][0]["accent"], "flamingo");
    assert_eq!(listed["profiles"][0]["wallpaper"], true);
    assert_eq!(home.settings(), after);
    client
        .call("theme.profile_try", name.clone())
        .unwrap()
        .unwrap();
    assert_eq!(
        scheme_and_trying(&socket),
        (json!("catppuccin-latte"), json!(true))
    );
    eventually(SHORT_WAIT, || text_size(&socket).1 == 1.3);
    let trial = fs::read_to_string(core.dir.join("trial-settings.toml")).unwrap();
    assert!(
        trial.contains("darken = 16") && trial.contains("blur = 3") && trial.contains("size = 48")
    );
    assert_eq!(home.settings(), after);
    assert_eq!(
        client
            .call("theme.profile_try", name.clone())
            .unwrap()
            .unwrap_err()
            .code,
        "busy"
    );
    client.call("settings.revert", json!({})).unwrap().unwrap();
    assert_eq!(scheme_and_trying(&socket), (json!("mars"), json!(false)));
    eventually(SHORT_WAIT, || text_size(&socket).1 == 1.0);
    assert_eq!(home.settings(), after);
    kept_look(&home, &core, name);
}

fn kept_look(home: &Home, core: &Core, name: Value) {
    let socket = core.socket();
    let mut client = core.client(Role::Ctl);
    client
        .call("theme.profile_try", name.clone())
        .unwrap()
        .unwrap();
    client.call("settings.save", json!({})).unwrap().unwrap();
    assert_eq!(
        scheme_and_trying(&socket),
        (json!("catppuccin-latte"), json!(false))
    );
    let saved = home.settings();
    assert!(
        saved.contains("flamingo")
            && saved.contains("night=\"nord\"")
            && saved.contains("key=\"keep\"")
    );
    let settings = saved.parse::<toml_edit::DocumentMut>().unwrap();
    let restored = settings["wallpaper"]["file"].as_str().unwrap();
    assert_eq!(fs::read(restored).unwrap(), PICTURE);
    client.call("theme.profile_delete", name).unwrap().unwrap();
    assert_eq!(fs::read(restored).unwrap(), PICTURE);
}

#[test]
fn invalid_profiles_leave_the_current_look_and_other_files_alone() {
    let home = Home::new("bad-profiles");
    let core = home.core_over("theme,files", &home.real_prefix());
    let mut client = core.client(Role::Ctl);
    for name in ["", ".hidden", "../outside", "bad/name", "two\nlines"] {
        let args = json!({"name":name});
        assert!(client.call("theme.profile_save", args).unwrap().is_err());
    }
    let seed = json!({"name":"One"});
    client
        .call("theme.profile_save", seed.clone())
        .unwrap()
        .unwrap();
    let exported = client.call("theme.profile_export", seed).unwrap().unwrap();
    let path = Path::new(exported["path"].as_str().unwrap());
    let original: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    for (key, value) in [
        ("picture_bytes", json!(10)),
        ("name", json!("../oops")),
        ("blur", json!(110)),
        ("scheme", json!("gone")),
        ("pointer", json!({"theme":"missing"})),
        ("code", json!({"id":"missing","family":"Unknown"})),
        ("apps", json!({"browser":"other"})),
    ] {
        let mut bad = original.clone();
        bad["name"] = json!("Two");
        bad[key] = value;
        fs::write(path, format!("{bad}\n")).unwrap();
        assert!(profile_picker(&core, Some(path)).is_err(), "{key}");
    }
    assert_eq!(
        client.call("theme.profiles", json!({})).unwrap().unwrap()["profiles"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(home.settings().is_empty());
    assert!(!core.dir.join("trial-settings.toml").exists());
}
