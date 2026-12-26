#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};

use common::{Core, LONG_WAIT, calls, eventually, logging_script, snap};
use mars_core_proto::Role;
use serde_json::{Value, json};

const INITIAL: &str = "installed:Initial";
const SETTINGS: &str = "config/mars/settings.toml";
const STATE: &str = "state/mars/pointer";
const IMPORTS: &str = "data/mars/pointers";
const SOCKET: &str = "run/hypr/POINTER/.socket.sock";
const SIZE: u32 = 36;

fn arrow() -> Vec<u8> {
    let words: [u32; 17] = [
        u32::from_le_bytes(*b"Xcur"),
        16,
        0x0001_0000,
        1,
        0xfffd_0002,
        24,
        28,
        36,
        0xfffd_0002,
        24,
        1,
        1,
        1,
        0,
        0,
        0,
        0xff00_0000,
    ];
    words.into_iter().flat_map(u32::to_le_bytes).collect()
}

fn theme(folder: &Path, name: &str, cursor: &[u8]) {
    fs::create_dir_all(folder.join("cursors")).unwrap();
    fs::write(
        folder.join("index.theme"),
        format!("[Icon Theme]\nName={name}\n"),
    )
    .unwrap();
    fs::write(folder.join("cursors/left_ptr"), cursor).unwrap();
}

struct Home {
    root: PathBuf,
    requests: Receiver<String>,
    hyprland: Option<JoinHandle<()>>,
}

impl Home {
    fn new(name: &str) -> Self {
        use std::io::{Read, Write};

        let root = env::temp_dir().join(format!("mars-core-pointer-{}-{name}", process::id()));
        common::remove_dir_if_present(&root);
        for folder in [
            "run/hypr/POINTER",
            "bin",
            "config/mars/theme",
            "system",
            "replay",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let source = root.join("prefix/share/mars/theme");
        for dir in ["schemes", "templates", "pointers"] {
            fs::create_dir_all(source.join(dir)).unwrap();
        }
        fs::write(
            source.join("base.toml"),
            include_str!("../../../../../theme/base.toml"),
        )
        .unwrap();
        fs::write(
            source.join("schemes/mars.toml"),
            include_str!("../../../../../theme/schemes/mars.toml"),
        )
        .unwrap();
        fs::write(
            source.join("templates/colors.css"),
            include_str!("../../../../../theme/templates/colors.css"),
        )
        .unwrap();
        theme(&root.join("data/icons/Initial"), "Initial", &arrow());
        let settings =
            format!("[pointer]\ntheme = \"{INITIAL}\"\ncolour = \"original\"\nsize = {SIZE}\n");
        fs::write(root.join(SETTINGS), settings).unwrap();
        logging_script(&root.join("bin"), "gsettings", "exit 0");
        logging_script(&root.join("bin"), "mars-theme", "exit 0");
        let listener = UnixListener::bind(root.join(SOCKET)).unwrap();
        let (send, requests) = mpsc::channel();
        let hyprland = thread::spawn(move || {
            for connection in listener.incoming() {
                let mut stream = connection.unwrap();
                let mut bytes = [0; 256];
                let count = stream.read(&mut bytes).unwrap();
                if count == 0 {
                    break;
                }
                send.send(str::from_utf8(&bytes[..count]).unwrap().to_string())
                    .unwrap();
                stream.write_all(b"ok").unwrap();
            }
        });
        Self {
            root,
            requests,
            hyprland: Some(hyprland),
        }
    }

    fn core(&self) -> Core {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            env::var("PATH").unwrap()
        );
        let core = Core::start_with(
            &["--modules", "theme,settings,pointer"],
            &[
                ("HOME", self.root.to_str().unwrap()),
                ("MARS_PREFIX", self.root.join("prefix").to_str().unwrap()),
                (
                    "MARS_CORE_HTTP_REPLAY",
                    self.root.join("replay").to_str().unwrap(),
                ),
                ("XDG_RUNTIME_DIR", self.root.join("run").to_str().unwrap()),
                (
                    "XDG_CONFIG_HOME",
                    self.root.join("config").to_str().unwrap(),
                ),
                ("XDG_DATA_HOME", self.root.join("data").to_str().unwrap()),
                ("XDG_DATA_DIRS", self.root.join("system").to_str().unwrap()),
                ("XDG_STATE_HOME", self.root.join("state").to_str().unwrap()),
                ("XDG_CACHE_HOME", self.root.join("cache").to_str().unwrap()),
                ("HYPRLAND_INSTANCE_SIGNATURE", "POINTER"),
                ("PATH", &path),
            ],
        );
        assert_eq!(snap(&core.socket(), "settings.window")["open"], false);
        assert_eq!(snap(&core.socket(), "theme")["trying"], false);
        core
    }

    fn applied(&self, core: &Core) -> String {
        let command = self
            .requests
            .recv_timeout(LONG_WAIT)
            .unwrap_or_else(|error| panic!("waiting for setcursor: {error}\n{}", core.log()));
        let name = command
            .strip_prefix("setcursor ")
            .unwrap()
            .strip_suffix(&format!(" {SIZE}"))
            .unwrap();
        assert!(name.starts_with("mars-pointer-"));
        let state = format!("{name} {SIZE}\n");
        eventually(LONG_WAIT, || {
            fs::read_to_string(self.root.join(STATE)).is_ok_and(|text| text == state)
        });
        let installed = self.root.join("data/icons").join(name);
        assert!(installed.join("hyprcursors/left_ptr.hlc").is_file());
        assert!(installed.join("cursors/left_ptr").is_file());
        assert_eq!(
            fs::read_to_string(self.root.join("data/icons/default/index.theme")).unwrap(),
            format!("[Icon Theme]\nInherits={name}\n")
        );
        let logged = calls(&self.root.join("bin"));
        let set = "gsettings set org.gnome.desktop.interface";
        assert!(logged.contains(&format!("{set} cursor-theme {name}")));
        assert!(logged.contains(&format!("{set} cursor-size {SIZE}")));
        name.to_string()
    }

    fn archive(&self, cursor: &[u8]) -> PathBuf {
        let source = self.root.join("download");
        theme(&source.join("Fancy"), "Bright Pink", cursor);
        let archive = self.root.join("Fancy theme.tar.gz");
        let status = Command::new("bsdtar")
            .current_dir(source)
            .arg("-czf")
            .arg(&archive)
            .arg("Fancy")
            .status()
            .unwrap();
        assert!(status.success());
        archive
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        drop(UnixStream::connect(self.root.join(SOCKET)).unwrap());
        self.hyprland.take().unwrap().join().unwrap();
        common::remove_dir_if_present(&self.root);
    }
}

fn choices(core: &Core, saved: &str, shown: &str) -> Value {
    let socket = core.socket();
    let choice = |theme: &str| json!({"theme": theme, "colour": "original", "size": SIZE});
    eventually(LONG_WAIT, || {
        let pointer = snap(&socket, "pointer");
        pointer["saved"] == choice(saved)
            && pointer["in_effect"] == choice(shown)
            && pointer["busy"].is_null()
    });
    eventually(LONG_WAIT, || {
        snap(&socket, "theme")["trying"] == (saved != shown)
    });
    snap(&socket, "pointer")["themes"].take()
}

fn previews(core: &Core, id: &str) {
    let pictures = core
        .client(Role::Ctl)
        .call("pointer.pictures", json!({"theme": id}))
        .unwrap()
        .unwrap();
    assert_eq!(pictures["custom"], false);
    for field in ["arrow", "hand", "text"] {
        let path = Path::new(pictures[field].as_str().unwrap());
        assert!(path.starts_with(core.dir.join("cache/mars/pointers/cards")));
        assert!(fs::read(path).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}

#[test]
fn a_manually_installed_theme_appears_while_running_and_survives_cancel() {
    let home = Home::new("manual");
    let core = home.core();
    let initial = home.applied(&core);
    assert_eq!(
        choices(&core, INITIAL, INITIAL).as_array().unwrap().len(),
        1
    );
    let folder = home.root.join("data/icons/Fancy");
    theme(&folder, "Bright Pink", &arrow());
    let id = "installed:Fancy";
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "pointer")["themes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| {
                entry["id"] == id
                    && entry["source"] == "installed"
                    && entry["name"] == "Bright Pink"
            })
    });
    previews(&core, id);
    let mut client = core.client(Role::Ctl);
    client
        .call("pointer.try", json!({"theme": id}))
        .unwrap()
        .unwrap();
    assert_ne!(home.applied(&core), initial);
    assert_eq!(choices(&core, INITIAL, id).as_array().unwrap().len(), 2);
    client.call("settings.revert", json!({})).unwrap().unwrap();
    assert_eq!(home.applied(&core), initial);
    assert_eq!(
        choices(&core, INITIAL, INITIAL).as_array().unwrap().len(),
        2
    );
    assert_eq!(fs::read(folder.join("cursors/left_ptr")).unwrap(), arrow());
}

#[test]
fn a_changed_shape_rebuilds_and_a_removed_theme_does_not_select_another() {
    let home = Home::new("updated");
    let original = home.root.join("data/icons/Initial");
    let hand = original.join("cursors/pointer");
    fs::write(&hand, arrow()).unwrap();
    theme(&home.root.join(".icons/Other"), "Other", &arrow());
    let core = home.core();
    let first = home.applied(&core);
    let mut changed = arrow();
    *changed.last_mut().unwrap() = 0x80;
    fs::write(&hand, changed).unwrap();
    assert_ne!(home.applied(&core), first);
    fs::rename(&original, home.root.join("removed")).unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "pointer")["themes"]
            .as_array()
            .unwrap()
            .len()
            == 1
    });
    assert_eq!(
        snap(&core.socket(), "pointer")["in_effect"]["theme"],
        INITIAL
    );
    assert!(home.requests.try_recv().is_err());
    core.client(Role::Ctl)
        .call("pointer.try", json!({"theme":"installed:Other"}))
        .unwrap()
        .unwrap();
    home.applied(&core);
    choices(&core, INITIAL, "installed:Other");
}

#[test]
fn closing_settings_during_a_build_cancels_the_first_import() {
    let home = Home::new("closing");
    let bin = home.root.join("bin");
    logging_script(
        &bin,
        "mars-ui",
        r#"exec timeout 8 sh -c 'until test -e "$HOME/close"; do sleep 0.02; done'"#,
    );
    let core = home.core();
    let initial = home.applied(&core);
    let archive = home.archive(&arrow());
    logging_script(
        &bin,
        "hyprcursor-util",
        r#"timeout 8 sh -c 'until test -e "$HOME/finish"; do sleep 0.02; done' || exit 1
PATH=${PATH#*:}
exec hyprcursor-util "$@""#,
    );
    let mut client = core.client(Role::Ctl);
    client.call("settings.open", json!({})).unwrap().unwrap();
    assert_eq!(snap(&core.socket(), "settings.window")["open"], true);
    let import = thread::spawn(move || {
        client
            .call("pointer.import", json!({"path":archive}))
            .unwrap()
            .unwrap()
    });
    eventually(LONG_WAIT, || {
        calls(&bin)
            .iter()
            .any(|call| call.starts_with("hyprcursor-util --create"))
    });
    fs::write(home.root.join("close"), []).unwrap();
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "settings.window")["open"] == false
            && snap(&core.socket(), "pointer")["busy"].is_null()
    });
    fs::write(home.root.join("finish"), []).unwrap();
    assert_eq!(import.join().unwrap(), json!({}));
    assert_eq!(
        choices(&core, INITIAL, INITIAL).as_array().unwrap().len(),
        1
    );
    assert!(home.root.join(IMPORTS).read_dir().unwrap().next().is_none());
    assert_eq!(
        fs::read_to_string(home.root.join(STATE)).unwrap(),
        format!("{initial} {SIZE}\n")
    );
    assert!(home.requests.try_recv().is_err());
}

fn imported_trial(home: &Home, core: &Core, archive: &Path, initial: &str) -> String {
    core.client(Role::Ctl)
        .call("pointer.import", json!({"path": archive}))
        .unwrap()
        .unwrap();
    assert_ne!(home.applied(core), initial);
    eventually(LONG_WAIT, || {
        snap(&core.socket(), "pointer")["in_effect"]["theme"] != INITIAL
    });
    let state = snap(&core.socket(), "pointer");
    let id = state["in_effect"]["theme"].as_str().unwrap();
    assert!(id.starts_with("imported-"));
    let themes = choices(core, INITIAL, id);
    assert!(themes.as_array().unwrap().iter().any(|entry| {
        entry["id"] == id && entry["name"] == "Bright Pink" && entry["source"] == "imported"
    }));
    assert!(home.root.join(IMPORTS).join(id).join(".trial").is_file());
    id.to_string()
}

#[test]
fn cancelling_an_import_removes_the_trial_and_restores_the_original() {
    let home = Home::new("cancel");
    let core = home.core();
    let initial = home.applied(&core);
    let before = choices(&core, INITIAL, INITIAL);
    let archive = home.archive(&arrow());
    let downloaded = fs::read(&archive).unwrap();
    let id = imported_trial(&home, &core, &archive, &initial);
    previews(&core, &id);
    core.client(Role::Ctl)
        .call("settings.revert", json!({}))
        .unwrap()
        .unwrap();
    assert_eq!(home.applied(&core), initial);
    assert_eq!(choices(&core, INITIAL, INITIAL), before);
    assert!(!home.root.join(IMPORTS).join(id).exists());
    assert_eq!(fs::read(archive).unwrap(), downloaded);
}

#[test]
fn saving_an_import_keeps_both_themes_across_a_restart() {
    let home = Home::new("save");
    let mut core = home.core();
    let initial = home.applied(&core);
    let archive = home.archive(&arrow());
    let id = imported_trial(&home, &core, &archive, &initial);
    core.client(Role::Ctl)
        .call("settings.save", json!({}))
        .unwrap()
        .unwrap();
    let themes = choices(&core, &id, &id);
    let folder = home.root.join(IMPORTS).join(&id);
    assert!(!folder.join(".trial").exists());
    core.restart();
    assert_eq!(choices(&core, &id, &id), themes);
    assert!(
        themes
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == INITIAL)
    );
    assert_eq!(fs::read(folder.join("cursors/left_ptr")).unwrap(), arrow());
    previews(&core, &id);
    let mut client = core.client(Role::Ctl);
    client
        .call("pointer.try", json!({"theme": INITIAL}))
        .unwrap()
        .unwrap();
    assert_eq!(home.applied(&core), initial);
    assert_eq!(choices(&core, &id, INITIAL), themes);
}

#[test]
fn a_broken_cursor_in_an_archive_never_changes_the_pointer() {
    let home = Home::new("broken");
    let core = home.core();
    let initial = home.applied(&core);
    let before = choices(&core, INITIAL, INITIAL);
    let settings = fs::read(home.root.join(SETTINGS)).unwrap();
    let archive = home.archive(b"Xcur");
    let error = core
        .client(Role::Ctl)
        .call("pointer.import", json!({"path": archive}))
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code, "failed");
    assert_eq!(choices(&core, INITIAL, INITIAL), before);
    assert_eq!(fs::read(home.root.join(SETTINGS)).unwrap(), settings);
    assert_eq!(
        fs::read_to_string(home.root.join(STATE)).unwrap(),
        format!("{initial} {SIZE}\n")
    );
    assert!(home.requests.try_recv().is_err());
    assert!(home.root.join(IMPORTS).read_dir().unwrap().next().is_none());
}
