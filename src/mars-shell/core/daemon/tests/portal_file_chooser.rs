#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use common::{Bus, BusKind, Core, LONG_WAIT, SHORT_WAIT, eventually, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::{Value, json};
use zbus::zvariant::{ObjectPath, OwnedValue, Value as BusValue};

const NAME: &str = "org.mars.DevPortal";
const PATH: &str = "/org/freedesktop/portal/desktop";
const CHOOSER: &str = "org.freedesktop.impl.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const HANDLE: &str = "/org/freedesktop/portal/desktop/request/1_42/t1";
const PROMPT_POLL: Duration = Duration::from_millis(20);

type Answer = (u32, HashMap<String, OwnedValue>);

struct World {
    _bus: Bus,
    home: PathBuf,
    core: Core,
    rt: tokio::runtime::Runtime,
    app: zbus::Connection,
}

impl World {
    fn start(name: &str, modules: &str) -> World {
        let bus = Bus::start(BusKind::Session);
        let home = std::env::temp_dir().join(format!(
            "mars-core-portal-chooser-{}-{name}",
            std::process::id()
        ));
        common::remove_dir_if_present(&home);
        fs::create_dir_all(home.join("Pictures")).unwrap();
        fs::write(home.join("Pictures/sea.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        let home_text = home.to_str().unwrap();
        let state = format!("{home_text}/.local/state");
        let core = Core::start_with(
            &["--modules", modules],
            &[
                ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
                ("HOME", home_text),
                ("XDG_STATE_HOME", state.as_str()),
            ],
        );
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let app = rt.block_on(async {
            zbus::connection::Builder::address(bus.address.as_str())
                .unwrap()
                .build()
                .await
                .unwrap()
        });
        World {
            _bus: bus,
            home,
            core,
            rt,
            app,
        }
    }

    fn install_settings(&self) {
        let applications = self.home.join(".local/share/applications");
        fs::create_dir_all(&applications).unwrap();
        fs::write(
            applications.join("com.marslinux.settings.desktop"),
            "[Desktop Entry]\nType=Application\nName=Settings\nExec=true\nIcon=com.marslinux.settings\n",
        )
        .unwrap();
    }

    fn owned(self) -> World {
        eventually(SHORT_WAIT, || {
            snap(&self.core.socket(), "portal")["owned"] == true
        });
        self
    }

    fn open_file(
        &self,
        options: HashMap<&'static str, BusValue<'static>>,
    ) -> thread::JoinHandle<Answer> {
        self.ask("OpenFile", options)
    }

    fn ask(
        &self,
        method: &'static str,
        options: HashMap<&'static str, BusValue<'static>>,
    ) -> thread::JoinHandle<Answer> {
        let app = self.app.clone();
        let handle = self.rt.handle().clone();
        thread::spawn(move || {
            handle.block_on(async move {
                let chooser = zbus::Proxy::new(&app, NAME, PATH, CHOOSER).await.unwrap();
                let request = ObjectPath::try_from(HANDLE).unwrap();
                chooser
                    .call(method, &(request, "org.example.App", "", "Open", options))
                    .await
                    .unwrap()
            })
        })
    }

    fn close(&self) {
        self.rt.block_on(async {
            let request = zbus::Proxy::new(&self.app, NAME, HANDLE, REQUEST)
                .await
                .unwrap();
            request.call::<_, _, ()>("Close", &()).await.unwrap();
        });
    }

    fn pick_row(&self) -> Value {
        let deadline = Instant::now() + LONG_WAIT;
        loop {
            let rows = snap(&self.core.socket(), "prompts");
            let row = rows
                .as_array()
                .into_iter()
                .flatten()
                .find(|row| row["kind"] == "files.pick");
            if let Some(row) = row {
                return row.clone();
            }
            assert!(
                Instant::now() < deadline,
                "no pick row; core said:\n{}",
                self.core.log()
            );
            thread::sleep(PROMPT_POLL);
        }
    }

    fn no_pick_row(&self) {
        eventually(SHORT_WAIT, || {
            let rows = snap(&self.core.socket(), "prompts");
            !rows
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| row["kind"] == "files.pick")
        });
    }

    fn picture(&self) -> String {
        self.home
            .join("Pictures/sea.png")
            .to_str()
            .unwrap()
            .to_string()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        common::remove_dir_if_present(&self.home);
    }
}

fn uris(answer: &Answer) -> Vec<String> {
    Vec::<String>::try_from(answer.1["uris"].try_clone().unwrap()).unwrap()
}

fn answered_choices(answer: &Answer) -> Vec<(String, String)> {
    Vec::<(String, String)>::try_from(answer.1["choices"].try_clone().unwrap()).unwrap()
}

fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = pairs
        .iter()
        .map(|(id, value)| (id.to_string(), value.to_string()));
    owned.collect()
}

fn offered_choices() -> BusValue<'static> {
    let encodings = vec![("utf8", "Unicode (UTF-8)"), ("latin1", "Western")];
    BusValue::from(vec![
        ("encoding", "Encoding", encodings, ""),
        ("read-only", "Open read-only", vec![], "true"),
        (
            "eol",
            "Line endings",
            vec![("lf", "Unix"), ("crlf", "Windows")],
            "crlf",
        ),
    ])
}

fn answered(ui: &mut Client, row: &Value, paths: &[&str], folder: &str) {
    let answer =
        json!({"id": row["id"], "paths": paths, "folder": folder, "width": 900, "height": 600});
    ui.call("prompt.answer", answer).unwrap().unwrap();
}

#[test]
fn an_app_opens_a_file_through_the_dev_portal_and_gets_its_uri() {
    let world = World::start("open", "portal,files").owned();
    let mut ui = world.core.client(Role::Ui);
    let pictures = format!("{}/Pictures\0", world.home.display()).into_bytes();
    let images = ("Images", vec![(0_u32, "*.png")]);
    let options = HashMap::from([
        ("handle_token", BusValue::from("t1")),
        ("modal", BusValue::from(true)),
        ("accept_label", BusValue::from("_Open")),
        ("filters", BusValue::from(vec![images.clone()])),
        ("current_filter", BusValue::from(images)),
        ("current_folder", BusValue::from(pictures)),
    ]);
    let asked = world.open_file(options);
    let row = world.pick_row();
    assert_eq!(row["mode"], "open");
    assert_eq!(row["title"], "Open");
    assert_eq!(row["accept"], "Open");
    assert_eq!(row["app"]["name"], "org.example.App");
    assert_eq!(row["filters"], json!([{"name": "Images"}]));
    let picture = world.picture();
    answered(
        &mut ui,
        &row,
        &[&picture],
        &format!("{}/Pictures", world.home.display()),
    );
    let answer = asked.join().unwrap();
    assert_eq!(answer.0, 0);
    assert_eq!(uris(&answer), [format!("file://{picture}")]);
    world.no_pick_row();
}

#[test]
fn closing_the_request_takes_the_pick_away() {
    let world = World::start("close", "portal,files").owned();
    let _ui = world.core.client(Role::Ui);
    let asked = world.open_file(HashMap::new());
    world.pick_row();
    world.close();
    let answer = asked.join().unwrap();
    assert_eq!(answer.0, 2);
    world.no_pick_row();
}

#[test]
fn the_wallpaper_page_asks_for_pictures_in_its_own_name() {
    let world = World::start("wallpaper", "wallpaper,files");
    world.install_settings();
    let mut ui = world.core.client(Role::Ui);
    let socket = world.core.socket();
    let asked = thread::spawn(move || {
        let mut ctl = Client::connect(&socket, Role::Ctl).unwrap();
        ctl.call("wallpaper.choose", json!({})).unwrap().unwrap()
    });
    let row = world.pick_row();
    assert_eq!(row["title"], "Wallpaper");
    assert_eq!(
        row["app"],
        json!({"name": "Settings", "icon": "com.marslinux.settings"})
    );
    assert_eq!(row["filters"], json!([{"name": "Pictures"}]));
    assert_eq!(row["folder"], format!("{}/Pictures", world.home.display()));
    let picture = world.picture();
    answered(
        &mut ui,
        &row,
        &[&picture],
        &format!("{}/Pictures", world.home.display()),
    );
    assert_eq!(asked.join().unwrap(), json!({"path": picture}));
}

#[test]
fn an_app_s_choices_reach_the_prompt_row_and_come_back_as_picked() {
    let world = World::start("choices", "portal,files").owned();
    let mut ui = world.core.client(Role::Ui);
    let options = HashMap::from([
        ("handle_token", BusValue::from("t1")),
        ("choices", offered_choices()),
    ]);
    let asked = world.open_file(options);
    let row = world.pick_row();
    assert_eq!(
        row["choices"],
        json!([
            {"id": "encoding", "label": "Encoding", "value": "utf8", "options": [
                {"id": "utf8", "label": "Unicode (UTF-8)"}, {"id": "latin1", "label": "Western"}]},
            {"id": "read-only", "label": "Open read-only", "value": "true", "options": []},
            {"id": "eol", "label": "Line endings", "value": "crlf", "options": [
                {"id": "lf", "label": "Unix"}, {"id": "crlf", "label": "Windows"}]},
        ])
    );
    let picture = world.picture();
    let answer = json!({
        "id": row["id"], "paths": [picture], "width": 900, "height": 600,
        "choices": [["read-only", "false"], ["encoding", "latin1"], ["eol", "cr"], ["other", "x"]],
    });
    ui.call("prompt.answer", answer).unwrap().unwrap();
    let answer = asked.join().unwrap();
    assert_eq!(answer.0, 0);
    assert_eq!(
        answered_choices(&answer),
        pairs(&[
            ("encoding", "latin1"),
            ("read-only", "false"),
            ("eol", "crlf")
        ])
    );
}

#[test]
fn a_save_answers_the_initial_choices_when_the_ui_sends_none() {
    let world = World::start("save-choices", "portal,files").owned();
    let mut ui = world.core.client(Role::Ui);
    let options = HashMap::from([
        ("handle_token", BusValue::from("t1")),
        ("current_name", BusValue::from("notes.txt")),
        ("choices", offered_choices()),
    ]);
    let asked = world.ask("SaveFile", options);
    let row = world.pick_row();
    assert_eq!(row["mode"], "save");
    assert_eq!(row["choices"][1]["value"], "true");
    let pictures = format!("{}/Pictures", world.home.display());
    let answer = json!({
        "id": row["id"], "paths": [pictures], "name": "notes.txt", "width": 900, "height": 600,
    });
    ui.call("prompt.answer", answer).unwrap().unwrap();
    let answer = asked.join().unwrap();
    assert_eq!(answer.0, 0);
    assert_eq!(uris(&answer), [format!("file://{pictures}/notes.txt")]);
    assert_eq!(
        answered_choices(&answer),
        pairs(&[("encoding", "utf8"), ("read-only", "true"), ("eol", "crlf")])
    );
}

#[test]
fn a_pick_with_no_choices_shows_none_and_answers_none() {
    let world = World::start("no-choices", "portal,files").owned();
    let mut ui = world.core.client(Role::Ui);
    let asked = world.open_file(HashMap::from([("handle_token", BusValue::from("t1"))]));
    let row = world.pick_row();
    assert_eq!(row["choices"], json!([]));
    let picture = world.picture();
    let answer = json!({
        "id": row["id"], "paths": [picture], "width": 900, "height": 600,
        "choices": [["encoding", "latin1"]],
    });
    ui.call("prompt.answer", answer).unwrap().unwrap();
    let answer = asked.join().unwrap();
    assert_eq!(answer.0, 0);
    assert!(!answer.1.contains_key("choices"));
}
