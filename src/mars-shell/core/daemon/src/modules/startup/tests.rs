use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process;
use std::process::Command;

use serde_json::Value;

use super::commands;
use super::entries_watch::Change;
use super::found::found;
use super::generator_env::assignment;
use super::listed::starts_at_login;
use super::mars_app_by_name::added_entries_name_mars_app_by_name;
use super::places::Places;
use crate::util::desktop::{AppIndex, Entry};
use crate::util::inotify::{Event, Happened};

mod apps;

const GENERATOR: &str = "/usr/lib/systemd/user-generators/systemd-xdg-autostart-generator";
const STARTED_UNITS: &str = "xdg-desktop-autostart.target.wants";
const CONDITION: &str = "ExecCondition=";

struct World {
    root: PathBuf,
    places: Places,
    apps: AppIndex,
}

impl World {
    fn new(name: &str) -> World {
        let root = env::temp_dir().join(format!("mars-startup-{}-{name}", process::id()));
        if root.exists() {
            fs::remove_dir_all(&root).unwrap();
        }
        let places = Places {
            user: root.join("config/autostart"),
            system: vec![root.join("etc1/autostart"), root.join("etc2/autostart")],
            desktops: vec!["Hyprland".into()],
            generator_path: vec![root.join("bin")],
            languages: vec!["C".into()],
        };
        for dir in [&places.user, &places.system[0], &places.system[1]] {
            fs::create_dir_all(dir).unwrap();
        }
        let world = World {
            root,
            places,
            apps: AppIndex::of(&[]),
        };
        world.program("bin/present");
        world.program("elsewhere/outside");
        world
    }

    fn program(&self, relative: &str) -> PathBuf {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn user(&self, name: &str, text: impl AsRef<[u8]>) -> PathBuf {
        let path = self.places.user.join(name);
        fs::write(&path, text).unwrap();
        path
    }

    fn system(&self, at: usize, name: &str, text: &str) {
        fs::write(self.places.system[at].join(name), text).unwrap();
    }

    fn list(&self) -> Vec<Value> {
        commands::list(&self.places, &self.apps)["entries"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn entry(&self, id: &str) -> Option<Value> {
        self.list().into_iter().find(|entry| entry["id"] == id)
    }

    fn set(&self, id: &str, on: bool) {
        commands::set(&self.places, &self.apps, id, on).unwrap();
    }

    fn ids(&self) -> Vec<String> {
        self.list()
            .iter()
            .map(|entry| entry["id"].as_str().unwrap().to_string())
            .collect()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).ok();
    }
}

fn app(extra: &str) -> String {
    format!("[Desktop Entry]\n{extra}Type=Application\nName=An app\nExec=present --quiet\n")
}

#[test]
fn a_user_file_shadows_a_system_one_and_the_first_system_folder_wins() {
    let world = World::new("precedence");
    world.system(0, "chat.desktop", &app("Name=Alice's Chat\n"));
    world.user("chat.desktop", "[Desktop Entry]\nHidden=true\n");
    world.system(0, "mail.desktop", &app("Hidden=true\n"));
    world.system(1, "mail.desktop", &app(""));
    world.system(1, "notes.desktop", &app("Name=Notes\n"));
    let chat = world.entry("chat.desktop").unwrap();
    assert_eq!(chat["on"], false);
    assert_eq!(chat["origin"], "system");
    assert_eq!(chat["name"], "Alice's Chat");
    assert_eq!(world.entry("mail.desktop"), None);
    assert_eq!(world.entry("notes.desktop").unwrap()["on"], true);
}

#[test]
fn only_entries_the_session_starts_are_listed() {
    let world = World::new("rules");
    world.user("gnome.desktop", app("OnlyShowIn=GNOME;\n"));
    world.user("nothypr.desktop", app("NotShowIn=Hyprland;\n"));
    world.user("skipped.desktop", app("X-systemd-skip=true\n"));
    world.user(
        "phase.desktop",
        app("X-GNOME-Autostart-Phase=Initialization\nOnlyShowIn=GNOME;\n"),
    );
    world.user(
        "noexec.desktop",
        "[Desktop Entry]\nType=Application\nName=X\n",
    );
    world.user(
        "link.desktop",
        "[Desktop Entry]\nType=Link\nURL=x\nExec=present\n",
    );
    world.user("gone.desktop", app("TryExec=missing\n"));
    world.user("disabled.desktop", app("X-GNOME-Autostart-enabled=false\n"));
    world.user(
        "conditional.desktop",
        app("AutostartCondition=GSettings a b\n"),
    );
    world.user("outside.desktop", app("").replace("present", "outside"));
    world.system(0, "gonesystem.desktop", &app("TryExec=missing\n"));
    assert_eq!(
        world.ids(),
        [
            "conditional.desktop",
            "disabled.desktop",
            "gone.desktop",
            "outside.desktop"
        ]
    );
    assert_eq!(world.entry("disabled.desktop").unwrap()["on"], true);
    assert_eq!(world.entry("conditional.desktop").unwrap()["on"], true);
    for missing in ["gone.desktop", "outside.desktop"] {
        let entry = world.entry(missing).unwrap();
        assert_eq!(entry["installed"], false, "{missing}");
        assert_eq!(entry["on"], false, "{missing}");
        assert_eq!(entry["removable"], true, "{missing}");
    }
}

#[test]
fn the_list_starts_what_the_real_generator_starts() {
    if !Path::new(GENERATOR).exists() {
        eprintln!("skipped: {GENERATOR} is not installed, so there is nothing to compare with");
        return;
    }
    let world = World::new("parity");
    write_parity_fixtures(&world);
    let started_by_list: BTreeSet<String> = found(&world.places)
        .iter()
        .filter(|item| starts_at_login(item, &world.places))
        .map(|item| item.unit_stem().to_string())
        .collect();
    assert_eq!(started_by_list, started_by_generator(&world));
    for starts in ["plain", "dupexecfirst", "lastfalse", "strvbadthengood"] {
        assert!(started_by_list.contains(starts), "{starts}");
    }
}

const AFTER_AN_APP: [(&str, &str); 34] = [
    ("plain.desktop", ""),
    ("hidden.desktop", "Hidden=true\n"),
    ("hiddenyes.desktop", "Hidden=Yes\n"),
    ("notboolean.desktop", "Hidden=maybe\n"),
    ("emptyboolean.desktop", "Hidden=\n"),
    ("lasthidden.desktop", "Hidden=false\nHidden=true\n"),
    ("lastfalse.desktop", "Hidden=true\nHidden=false\n"),
    ("badbooleanlast.desktop", "Hidden=true\nHidden=maybe\n"),
    ("otherbool.desktop", "[Other]\nHidden=maybe\n"),
    ("actionhidden.desktop", "[Desktop Action x]\nHidden=true\n"),
    ("skipped.desktop", "X-systemd-skip=yes\n"),
    ("badesccomment.desktop", "Comment=a\\q\n"),
    ("noequals.desktop", "noequals\n"),
    ("badheader.desktop", "[Other\n"),
    ("tryexec.desktop", "TryExec=missing\n"),
    ("duptryexec.desktop", "TryExec=missing\nTryExec=present\n"),
    ("emptytryexec.desktop", "TryExec=\n"),
    ("onlygnome.desktop", "OnlyShowIn=GNOME;\n"),
    ("onlyhypr.desktop", "OnlyShowIn=KDE;Hyprland;\n"),
    ("nothypr.desktop", "NotShowIn=Hyprland;\n"),
    (
        "dupstrv.desktop",
        "OnlyShowIn=GNOME;\nOnlyShowIn=Hyprland;\n",
    ),
    ("strvbadescape.desktop", "OnlyShowIn=GNOME\\q;\n"),
    (
        "strvbadthengood.desktop",
        "OnlyShowIn=GNOME\\q;\nOnlyShowIn=Hyprland;\n",
    ),
    ("phase.desktop", "X-GNOME-Autostart-Phase=Applications\n"),
    (
        "phasegnome.desktop",
        "X-GNOME-Autostart-Phase=Applications\nOnlyShowIn=GNOME;\n",
    ),
    (
        "phaseboth.desktop",
        "X-GNOME-Autostart-Phase=Panel\nOnlyShowIn=GNOME;Hyprland;\n",
    ),
    ("condition.desktop", "AutostartCondition=GSettings a b\n"),
    (
        "kdecondition.desktop",
        "X-KDE-autostart-condition=a:b:c:true\n",
    ),
    ("gnomeoff.desktop", "X-GNOME-Autostart-enabled=false\n"),
    ("noextension", ""),
    ("backup.desktop.bak", ""),
    ("swap.desktop~", ""),
    ("old.desktop.old", ""),
    (".dotted.desktop", ""),
];
const AFTER_TYPE_ONLY: [(&str, &str); 8] = [
    ("noexec.desktop", ""),
    ("emptyexec.desktop", "Exec=\n"),
    ("dupexecfirst.desktop", "Exec=present\nExec=missing\n"),
    ("dupexecmissing.desktop", "Exec=missing\nExec=present\n"),
    ("dupbadescape.desktop", "Exec=present\nExec=bad\\q\n"),
    ("badescexec.desktop", "Exec=sh -c \"present \\\"hi\\\"\"\n"),
    (
        "continued.desktop",
        "Exec=missing \\\n  more\nExec=present\n",
    ),
    ("escapedexec.desktop", "Exec=pre\\sent\n"),
];
const BEFORE_AN_APP: [(&str, &[u8]); 4] = [
    ("latin1comment.desktop", b"# caf\xe9\n; caf\xe9\n"),
    ("latin1name.desktop", b"[Desktop Entry]\nName=caf\xe9\n"),
    ("latin1other.desktop", b"X-Other=caf\xe9\n"),
    ("latin1group.desktop", b"[Other]\nName=caf\xe9\n"),
];

fn write_parity_fixtures(world: &World) {
    for (name, extra) in AFTER_AN_APP {
        world.user(name, app(extra));
    }
    for (name, body) in AFTER_TYPE_ONLY {
        world.user(name, format!("[Desktop Entry]\nType=Application\n{body}"));
    }
    for (name, start) in BEFORE_AN_APP {
        world.user(name, [start, app("").as_bytes()].concat());
    }
    let outside = world.root.join("elsewhere/outside");
    let outside = outside.to_string_lossy();
    let replaced = [
        ("link.desktop", "Application", "Link"),
        ("missing.desktop", "present", "missing"),
        ("absolute.desktop", "present", &*outside),
        ("notonpath.desktop", "present", "outside"),
        ("quoted.desktop", "present", "\"present\""),
        ("badescname.desktop", "Name=An app", "Name=A\\q"),
    ];
    for (name, from, to) in replaced {
        world.user(name, app("").replace(from, to));
    }
    world.user("notype.desktop", "[Desktop Entry]\nExec=present\n");
    world.user("shadowed.desktop", "[Desktop Entry]\nHidden=true\n");
    world.system(0, "shadowed.desktop", &app(""));
    world.system(0, "first.desktop", &app("Hidden=true\n"));
    world.system(1, "first.desktop", &app(""));
    world.system(1, "second.desktop", &app(""));
    fs::create_dir(world.places.user.join("folder.desktop")).unwrap();
    symlink(
        "nowhere.desktop",
        world.places.user.join("dangling.desktop"),
    )
    .unwrap();
    symlink(
        world.places.system[1].join("second.desktop"),
        world.places.user.join("linked.desktop"),
    )
    .unwrap();
}

fn started_by_generator(world: &World) -> BTreeSet<String> {
    let generated = world.root.join("generated");
    fs::create_dir_all(&generated).unwrap();
    let system_dirs: Vec<PathBuf> = world
        .places
        .system
        .iter()
        .map(|dir| dir.parent().unwrap().to_path_buf())
        .collect();
    let ran = Command::new(GENERATOR)
        .args([&generated, &generated, &generated])
        .env_clear()
        .env("HOME", &world.root)
        .env("XDG_CONFIG_HOME", world.places.user.parent().unwrap())
        .env("XDG_CONFIG_DIRS", env::join_paths(&system_dirs).unwrap())
        .env(
            "PATH",
            env::join_paths(&world.places.generator_path).unwrap(),
        )
        .status()
        .unwrap();
    assert!(ran.success());
    fs::read_dir(generated.join(STARTED_UNITS))
        .unwrap()
        .flatten()
        .filter(|unit| conditions_hold(&generated.join(unit.file_name())))
        .map(|unit| {
            let name = unit.file_name().into_string().unwrap();
            let stem = name.strip_prefix("app-").unwrap();
            stem.strip_suffix("@autostart.service").unwrap().to_string()
        })
        .collect()
}

fn conditions_hold(unit: &Path) -> bool {
    let text = fs::read_to_string(unit).unwrap();
    text.lines()
        .filter_map(|line| line.strip_prefix(CONDITION))
        .all(|condition| {
            Command::new("sh")
                .args(["-c", condition])
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("XDG_CURRENT_DESKTOP", "Hyprland")
                .status()
                .unwrap()
                .success()
        })
}

#[test]
fn off_writes_a_stub_for_a_system_entry_and_on_deletes_only_a_stub() {
    let world = World::new("system-switch");
    world.system(0, "chat.desktop", &app(""));
    world.set("chat.desktop", false);
    let stub = world.places.user.join("chat.desktop");
    assert_eq!(
        fs::read_to_string(&stub).unwrap(),
        "[Desktop Entry]\nHidden=true\n"
    );
    assert_eq!(world.entry("chat.desktop").unwrap()["on"], false);
    world.set("chat.desktop", true);
    assert!(!stub.exists());

    let copy = world.user("chat.desktop", app("Hidden=true\n"));
    world.set("chat.desktop", true);
    assert!(copy.exists());
    assert!(!fs::read_to_string(&copy).unwrap().contains("Hidden"));
}

#[test]
fn a_switch_keeps_every_other_line_of_an_apps_own_file() {
    let world = World::new("kept");
    let text = "# written by Alice's Chat\n[Desktop Entry]\nType=Application\nName=Chat\nName[de]=Plaudern\nExec=present --tray\nX-Foo=1\n\n[Desktop Action quiet]\nExec=present --quiet\n";
    let file = world.user("chat.desktop", text);
    world.set("chat.desktop", false);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        text.replace("X-Foo=1\n", "X-Foo=1\nHidden=true\n")
    );
    assert_eq!(world.entry("chat.desktop").unwrap()["origin"], "app");
    world.set("chat.desktop", true);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
}

#[test]
fn a_switch_keeps_a_comment_that_is_not_utf8() {
    let world = World::new("latin1-kept");
    let entry = app("");
    let text = [b"# caf\xe9\n".as_slice(), entry.as_bytes()].concat();
    let file = world.user("chat.desktop", &text);
    assert_eq!(world.entry("chat.desktop").unwrap()["on"], true);
    world.set("chat.desktop", false);
    assert_eq!(world.entry("chat.desktop").unwrap()["on"], false);
    let hidden = [text.as_slice(), b"Hidden=true\n"].concat();
    assert_eq!(fs::read(&file).unwrap(), hidden);
    world.set("chat.desktop", true);
    assert_eq!(fs::read(&file).unwrap(), text);
}

#[test]
fn a_linked_file_switched_off_becomes_a_file_and_its_target_stays() {
    let world = World::new("linked");
    let target = world.root.join("applications/chat.desktop");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, app("")).unwrap();
    let link = world.places.user.join("chat.desktop");
    symlink(&target, &link).unwrap();
    world.set("chat.desktop", false);
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_file());
    assert_eq!(
        fs::read_to_string(&link).unwrap(),
        format!("{}Hidden=true\n", app(""))
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), app(""));
    assert_eq!(world.entry("chat.desktop").unwrap()["on"], false);
}

#[test]
fn a_file_gone_before_the_switch_is_not_found_and_nothing_is_written() {
    let world = World::new("vanished");
    let gone = world.places.user.join("gone.desktop");
    let error = commands::set_hidden(&gone, None).unwrap_err();
    assert_eq!(error.code, "not_found");
    assert!(fs::symlink_metadata(&gone).is_err());
}

fn installed(world: &World, id: &str) -> AppIndex {
    let program = world.root.join("bin/present");
    AppIndex::of(&[Entry {
        id: id.into(),
        name: "Alice's Chat".into(),
        display_name: "Alice's Chat".into(),
        icon: Some("chat".into()),
        exec: format!("{} %U", program.display()),
        ..Entry::default()
    }])
}

#[test]
fn an_added_app_starts_through_mars_app_until_its_desktop_id_is_gone() {
    let mut world = World::new("add");
    world.apps = installed(&world, "chat.desktop");
    let offered = commands::apps(&world.places, &world.apps);
    assert_eq!(offered["apps"][0]["id"], "chat.desktop");

    commands::add(&world.places, &world.apps, "chat.desktop").unwrap();
    let text = fs::read_to_string(world.places.user.join("chat.desktop")).unwrap();
    assert!(
        text.contains("Exec=mars-app --login chat.desktop\n"),
        "{text}"
    );
    assert!(!text.contains("TryExec"), "{text}");
    assert!(text.contains("X-Mars-Added=true\n"), "{text}");
    world.program("bin/mars-app");
    let added = world.entry("chat.desktop").unwrap();
    assert_eq!(added["origin"], "you");
    assert_eq!(added["on"], true);
    assert_eq!(added["installed"], true);
    assert_eq!(added["removable"], true);
    assert_eq!(
        commands::apps(&world.places, &world.apps)["apps"],
        Value::Array(Vec::new())
    );

    let again = commands::add(&world.places, &world.apps, "chat.desktop").unwrap_err();
    assert_eq!(again.code, "already");
    world.apps = AppIndex::of(&[]);
    let uninstalled = world.entry("chat.desktop").unwrap();
    assert_eq!(uninstalled["installed"], false);
    assert_eq!(uninstalled["on"], false);
    commands::remove(&world.places, &world.apps, "chat.desktop").unwrap();
    assert_eq!(world.entry("chat.desktop"), None);
}

#[test]
fn an_app_already_starting_under_another_name_or_a_link_is_not_offered() {
    let mut world = World::new("offered");
    world.apps = installed(&world, "chat.desktop");
    world.user("chat", app(""));
    assert_eq!(
        commands::apps(&world.places, &world.apps)["apps"],
        Value::Array(Vec::new())
    );
    fs::remove_file(world.places.user.join("chat")).unwrap();
    let launcher = world.root.join("applications/chat.desktop");
    fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    fs::write(&launcher, app("")).unwrap();
    symlink(&launcher, world.places.user.join("chat-tray.desktop")).unwrap();
    assert_eq!(
        commands::apps(&world.places, &world.apps)["apps"],
        Value::Array(Vec::new())
    );
}

#[test]
fn only_your_entries_or_uninstalled_ones_can_be_removed() {
    let world = World::new("remove");
    world.user("chat.desktop", app(""));
    world.system(0, "mail.desktop", &app(""));
    for id in ["chat.desktop", "mail.desktop"] {
        let refused = commands::remove(&world.places, &world.apps, id).unwrap_err();
        assert_eq!(refused.code, "refused", "{id}");
    }
    assert!(world.places.user.join("chat.desktop").exists());
    world.user("gone.desktop", app("TryExec=missing\n"));
    commands::remove(&world.places, &world.apps, "gone.desktop").unwrap();
    assert!(!world.places.user.join("gone.desktop").exists());
    let unknown = commands::set(&world.places, &world.apps, "nothing.desktop", true).unwrap_err();
    assert_eq!(unknown.code, "not_found");
}

#[test]
fn environment_generator_lines_are_read_as_systemd_reads_them() {
    let cases = [
        ("PATH=/a:/b", Some(("PATH", "/a:/b"))),
        (
            "XDG_CONFIG_HOME='/home/alice/my config'",
            Some(("XDG_CONFIG_HOME", "/home/alice/my config")),
        ),
        ("A=\"x \\\"y\\\"\"", Some(("A", "x \"y\""))),
        ("EMPTY=", Some(("EMPTY", ""))),
        ("# comment=1", None),
        ("1BAD=x", None),
        ("no assignment", None),
    ];
    for (line, expected) in cases {
        let expected = expected.map(|(name, value)| (name.to_string(), value.to_string()));
        assert_eq!(assignment(line), expected, "{line}");
    }
}

#[test]
fn a_stale_copy_over_a_system_entry_never_blocks_switching_on() {
    let world = World::new("stale-copy");
    world.system(0, "chat.desktop", &app(""));
    let copy = world.user("chat.desktop", app("TryExec=missing\nHidden=true\n"));
    let entry = world.entry("chat.desktop").unwrap();
    assert_eq!(entry["installed"], true);
    assert_eq!(entry["on"], false);
    assert_eq!(entry["removable"], false);
    assert!(commands::set(&world.places, &world.apps, "chat.desktop", true).unwrap());
    assert!(!copy.exists());
    assert_eq!(world.entry("chat.desktop").unwrap()["on"], true);
    assert!(!commands::set(&world.places, &world.apps, "chat.desktop", true).unwrap());
}

#[test]
fn removing_an_entry_a_system_folder_also_has_leaves_it_off() {
    let world = World::new("remove-system-backed");
    world.system(0, "chat.desktop", &app("TryExec=missing\n"));
    let copy = world.user("chat.desktop", app("TryExec=missing\n"));
    let entry = world.entry("chat.desktop").unwrap();
    assert_eq!(entry["installed"], false);
    assert_eq!(entry["removable"], true);
    commands::remove(&world.places, &world.apps, "chat.desktop").unwrap();
    assert_eq!(
        fs::read_to_string(&copy).unwrap(),
        "[Desktop Entry]\nHidden=true\n"
    );
    assert_eq!(world.entry("chat.desktop"), None);
}

fn event(wd: i32, name: &str, flags: Happened) -> Event {
    Event {
        wd,
        name: Some(name.into()),
        flags,
    }
}

#[test]
fn the_watch_counts_entries_and_a_new_autostart_folder_but_not_temporaries() {
    let folders = [1, 2];
    let parents = [3];
    let of = |events: &[Event]| Change::of(events, &folders, &parents);
    assert_eq!(
        of(&[event(1, ".chat.desktop.mars-abc123", Happened::CREATE)]),
        Change::default()
    );
    assert_eq!(
        of(&[event(2, "chat.desktop", Happened::MOVED_TO)]),
        Change {
            entries: true,
            folders: false
        }
    );
    assert_eq!(
        of(&[event(3, "mimeapps.list", Happened::CLOSE_WRITE)]),
        Change::default()
    );
    assert_eq!(
        of(&[event(3, "autostart", Happened::CREATE | Happened::ISDIR)]),
        Change {
            entries: false,
            folders: true
        }
    );
    let overflow = Event {
        wd: -1,
        name: None,
        flags: Happened::QUEUE_OVERFLOW,
    };
    assert_eq!(
        of(&[overflow]),
        Change {
            entries: true,
            folders: true
        }
    );
}

#[test]
fn an_added_entry_naming_mars_app_by_path_is_rewritten_to_its_name_and_others_stay() {
    let world = World::new("by-name");
    let old = "[Desktop Entry]\nType=Application\nName=Chat\n\
               Exec=/home/alice/.local/share/mars/bin/mars-app --login chat.desktop\n\
               X-Mars-Added=true\n";
    let written_by_the_app = "[Desktop Entry]\nType=Application\nName=Mail\n\
                              Exec=/opt/mail/mars-app --login mail.desktop\n";
    let chat = world.user("chat.desktop", old);
    let mail = world.user("mail.desktop", written_by_the_app);

    added_entries_name_mars_app_by_name(&world.places.user);

    assert_eq!(
        fs::read_to_string(&chat).unwrap(),
        "[Desktop Entry]\nType=Application\nName=Chat\n\
         Exec=mars-app --login chat.desktop\nX-Mars-Added=true\n"
    );
    assert_eq!(fs::read_to_string(&mail).unwrap(), written_by_the_app);
}
