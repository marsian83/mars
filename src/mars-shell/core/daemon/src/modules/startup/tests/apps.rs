use super::*;
use crate::util::desktop::Entry;

fn installed(id: &str, exec: &str) -> Entry {
    Entry {
        id: id.into(),
        name: "An app".into(),
        exec: exec.into(),
        executable: exec.split(' ').next().unwrap().into(),
        ..Entry::default()
    }
}

fn app_of(world: &World, id: &str) -> Value {
    world.entry(id).unwrap()["app"].clone()
}

fn set_app(world: &World, app: &str, on: bool) -> bool {
    commands::set_app(&world.places, &world.apps, app, on).unwrap()
}

#[test]
fn an_entry_names_the_app_it_starts_by_its_file_its_link_or_else_its_program() {
    let mut world = World::new("app");
    world.apps = AppIndex::of(&[
        installed("chat.desktop", "other"),
        installed("org.example.Mail.desktop", "/opt/mail/present %U"),
        Entry {
            no_display: true,
            ..installed("outside.desktop", "elsewhere")
        },
    ]);
    world.user("chat.desktop", app(""));
    world.user("mail-tray.desktop", app(""));
    world.user("quiet.desktop", app("").replace("present", "outside"));
    let target = world.root.join("applications/org.example.Mail.desktop");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, app("").replace("present", "outside")).unwrap();
    symlink(&target, world.places.user.join("linked.desktop")).unwrap();
    assert_eq!(app_of(&world, "chat.desktop"), "chat.desktop");
    assert_eq!(
        app_of(&world, "mail-tray.desktop"),
        "org.example.Mail.desktop"
    );
    assert_eq!(app_of(&world, "linked.desktop"), "org.example.Mail.desktop");
    assert_eq!(app_of(&world, "quiet.desktop"), Value::Null);
}

#[test]
fn a_program_many_things_start_through_names_an_app_only_when_it_starts_that_app() {
    let mut world = World::new("through");
    for program in ["bin/env", "bin/flatpak", "bin/talk"] {
        world.program(program);
    }
    world.apps = AppIndex::of(&[
        installed("sync.desktop", "env SCALE=2 sync-client %U"),
        installed(
            "org.example.Radio.desktop",
            "flatpak run org.example.Radio @@u %U @@",
        ),
        installed("org.example.Talk.desktop", "talk open %U"),
    ]);
    let runs = |command: &str| app("").replace("present --quiet", command);
    world.user("backup.desktop", runs("env NIGHTLY=1 backup"));
    world.user("tray.desktop", runs("env SCALE=2 sync-client --tray"));
    world.user(
        "radio.desktop",
        runs("flatpak run org.example.Radio --quiet"),
    );
    world.user("chess.desktop", runs("flatpak run org.example.Chess"));
    world.user("talk-tray.desktop", runs("talk --tray"));
    assert_eq!(app_of(&world, "backup.desktop"), Value::Null);
    assert_eq!(app_of(&world, "tray.desktop"), "sync.desktop");
    assert_eq!(app_of(&world, "radio.desktop"), "org.example.Radio.desktop");
    assert_eq!(app_of(&world, "chess.desktop"), Value::Null);
    assert_eq!(
        app_of(&world, "talk-tray.desktop"),
        "org.example.Talk.desktop"
    );
}

#[test]
fn an_app_off_at_login_has_all_its_entries_off_and_asking_again_writes_nothing() {
    let mut world = World::new("app-off");
    world.apps = AppIndex::of(&[installed("chat.desktop", "present")]);
    world.user("chat.desktop", app(""));
    world.system(0, "chat-helper.desktop", &app(""));
    world.user("other.desktop", app("").replace("present", "sh"));
    assert!(set_app(&world, "chat.desktop", false));
    assert_eq!(world.entry("chat.desktop").unwrap()["on"], false);
    assert_eq!(world.entry("chat-helper.desktop").unwrap()["on"], false);
    assert!(!set_app(&world, "chat.desktop", false));
}

#[test]
fn an_app_on_at_login_starts_once_by_the_entry_of_its_own_name() {
    let mut world = World::new("app-on");
    world.apps = AppIndex::of(&[
        installed("chat.desktop", "present"),
        installed("notes.desktop", "outside"),
    ]);
    world.user("a-helper.desktop", app("Hidden=true\n"));
    world.user("chat.desktop", app("Hidden=true\n"));
    assert!(set_app(&world, "chat.desktop", true));
    assert_eq!(world.entry("chat.desktop").unwrap()["on"], true);
    assert_eq!(world.entry("a-helper.desktop").unwrap()["on"], false);
    assert!(!set_app(&world, "chat.desktop", true));

    assert!(set_app(&world, "notes.desktop", true));
    assert_eq!(world.entry("notes.desktop").unwrap()["origin"], "you");
    let gone = commands::set_app(&world.places, &world.apps, "gone.desktop", true);
    assert_eq!(gone.unwrap_err().code, "not_found");
}
