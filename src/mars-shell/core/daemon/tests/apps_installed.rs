#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::path::PathBuf;
use std::process;
use std::thread;
use std::time::Duration;

use common::{Core, LONG_WAIT, eventually, is_published_snap, remove_dir_if_present, until};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use serde_json::{Value, json};

const TOPIC: &str = "apps.installed";
const LONGER_THAN_CORE_WAITS: Duration = Duration::from_millis(600);

struct Machine {
    root: PathBuf,
}

impl Machine {
    fn new(name: &str) -> Machine {
        let root = common::scratch().join(format!("mars-core-apps-{}-{name}", process::id()));
        remove_dir_if_present(&root);
        for folder in ["pacman/local", "share/applications", "data/applications"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        Machine { root }
    }

    fn core(&self) -> Core {
        self.core_with(&["--modules", "apps", "--observe"])
    }

    fn core_with(&self, args: &[&str]) -> Core {
        let path = |name: &str| self.root.join(name).to_str().unwrap().to_string();
        Core::start_with(
            args,
            &[
                ("MARS_STORE_PACMAN_DB", &path("pacman")),
                ("XDG_DATA_DIRS", &path("share")),
                ("XDG_DATA_HOME", &path("data")),
            ],
        )
    }

    fn launcher(&self, folder: &str, id: &str, name: &str) {
        let text = format!("[Desktop Entry]\nType=Application\nName={name}\nExec=/bin/sh\n");
        let file = self.root.join(folder).join("applications").join(id);
        fs::write(file, text).unwrap();
    }

    fn record(&self, package: &str, launcher: &str) {
        let folder = self.root.join(format!("pacman/local/{package}-1-1"));
        fs::create_dir_all(&folder).unwrap();
        let desc = format!("%NAME%\n{package}\n\n%VERSION%\n1-1\n\n%SIZE%\n7\n\n");
        fs::write(folder.join("desc"), desc).unwrap();
        let files = format!("%FILES%\nusr/share/applications/{launcher}\n\n");
        fs::write(folder.join("files"), files).unwrap();
    }
}

impl Drop for Machine {
    fn drop(&mut self) {
        remove_dir_if_present(&self.root);
    }
}

struct Follower {
    client: Client,
    mirror: Mirror,
}

impl Follower {
    fn of(core: &Core) -> Follower {
        let mut client = core.client(Role::Ctl);
        client.sub(&[TOPIC]).unwrap().unwrap();
        let mut mirror = Mirror::new();
        mirror
            .apply(&until(&mut client, LONG_WAIT, is_published_snap))
            .unwrap();
        Follower { client, mirror }
    }

    fn shown(&self) -> Vec<(String, Option<String>)> {
        let rows = self.mirror.get(TOPIC).and_then(Value::as_array);
        rows.into_iter()
            .flatten()
            .map(|row| {
                (
                    row["name"].as_str().unwrap().to_string(),
                    row["package"].as_str().map(String::from),
                )
            })
            .collect()
    }

    fn sees(&mut self, wanted: &[(&str, Option<&str>)]) {
        while !self
            .shown()
            .iter()
            .map(|(name, package)| (name.as_str(), package.as_deref()))
            .eq(wanted.iter().copied())
        {
            let news = until(&mut self.client, LONG_WAIT, |_| true);
            self.mirror.apply(&news).ok();
        }
    }
}

fn inotify_queues(core: &Core) -> usize {
    fs::read_dir(format!("/proc/{}/fd", core.pid()))
        .unwrap()
        .flatten()
        .filter_map(|fd| fs::read_link(fd.path()).ok())
        .filter(|target| target.to_string_lossy().contains("inotify"))
        .count()
}

#[test]
fn an_install_and_a_removal_show_by_themselves_once_pacman_is_done() {
    let machine = Machine::new("live");
    machine.launcher("share", "pad.desktop", "Pad");
    machine.record("pad", "pad.desktop");
    let core = machine.core();
    let mut follower = Follower::of(&core);
    follower.sees(&[("Pad", Some("pad"))]);

    let lock = machine.root.join("pacman/db.lck");
    fs::write(&lock, "").unwrap();
    machine.launcher("share", "chat.desktop", "Chat");
    thread::sleep(LONGER_THAN_CORE_WAITS);
    let mut meanwhile = Follower::of(&core);
    meanwhile.sees(&[("Pad", Some("pad"))]);
    machine.record("chat", "chat.desktop");
    fs::remove_file(&lock).unwrap();
    follower.sees(&[("Chat", Some("chat")), ("Pad", Some("pad"))]);

    fs::remove_file(machine.root.join("share/applications/pad.desktop")).unwrap();
    machine.launcher("data", "webapp.desktop", "Webapp");
    follower.sees(&[("Chat", Some("chat")), ("Webapp", None)]);
}

#[test]
fn an_app_added_in_a_folder_while_nobody_follows_is_there_for_the_next_who_does() {
    let machine = Machine::new("reopened");
    machine.launcher("share", "pad.desktop", "Pad");
    fs::create_dir(machine.root.join("share/applications/games")).unwrap();
    let core = machine.core();
    let closed = inotify_queues(&core);
    let mut follower = Follower::of(&core);
    follower.sees(&[("Pad", None)]);
    drop(follower);
    eventually(LONG_WAIT, || inotify_queues(&core) == closed);
    machine.launcher("share", "games/chess.desktop", "Chess");
    let mut back = Follower::of(&core);
    back.sees(&[("Chess", None), ("Pad", None)]);
    fs::create_dir(machine.root.join("share/applications/tools")).unwrap();
    machine.launcher("share", "tools/ruler.desktop", "Ruler");
    back.sees(&[("Chess", None), ("Pad", None), ("Ruler", None)]);
}

#[test]
fn nothing_is_watched_while_nobody_follows() {
    let machine = Machine::new("closed");
    let core = machine.core();
    let mut client = core.client(Role::Ctl);
    client.sub(&["apps"]).unwrap().unwrap();
    until(&mut client, LONG_WAIT, is_published_snap);
    let closed = inotify_queues(&core);
    client.sub(&[TOPIC]).unwrap().unwrap();
    eventually(LONG_WAIT, || inotify_queues(&core) > closed);
    client.unsub(&[TOPIC]).unwrap();
    eventually(LONG_WAIT, || inotify_queues(&core) == closed);
}

#[test]
fn a_website_that_is_an_app_is_removed_by_its_launcher_and_nothing_else_is() {
    let machine = Machine::new("web");
    let core = machine.core_with(&["--modules", "apps"]);
    let folder = machine.root.join("data/applications");
    let site = "zen.webapp-6d652e08.desktop";
    let text = "[Desktop Entry]\nType=Application\nName=Vimeo\nExec=\"/bin/sh\" \"-taskbar-tab\" \"6d652e08\"\n";
    fs::write(folder.join(site), text).unwrap();
    machine.launcher("data", "pad.webapp-1.desktop", "Pad");
    let mut follower = Follower::of(&core);
    follower.sees(&[("Pad", None), ("Vimeo", None)]);
    let rows = follower.mirror.get(TOPIC).unwrap();
    assert_eq!(
        (rows[0]["from"].as_str(), rows[1]["from"].as_str()),
        (Some("hand"), Some("web"))
    );

    let mut client = core.client(Role::Ctl);
    for other in ["pad.webapp-1.desktop", "../zen.webapp-6d652e08.desktop"] {
        let refused = client
            .call("apps.remove_web_app", json!({"id": other}))
            .unwrap();
        assert_eq!(refused.unwrap_err().code, "not_found", "{other}");
    }
    client
        .call("apps.remove_web_app", json!({"id": site}))
        .unwrap()
        .unwrap();
    assert!(!folder.join(site).exists());
    follower.sees(&[("Pad", None)]);
}
