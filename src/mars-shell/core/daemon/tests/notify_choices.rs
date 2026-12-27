#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::fs;
use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use common::{Bus, BusKind, Core, SHORT_WAIT, eventually, next, published, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use mars_core_proto::mirror::Mirror;
use serde_json::{Value, json};

const APPS: &str = "notify.apps";
const STAYS_UNSAID_FOR: Duration = Duration::from_millis(300);

struct AppsPage {
    client: Client,
    mirror: Mirror,
}

impl AppsPage {
    fn opened(core: &Core) -> AppsPage {
        let mut client = core.client(Role::Ctl);
        client.sub(&[APPS]).unwrap().unwrap();
        AppsPage {
            client,
            mirror: Mirror::new(),
        }
    }

    #[track_caller]
    fn until(&mut self, holds: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        loop {
            let rows = self.mirror.get(APPS).and_then(Value::as_array).cloned();
            if let Some(rows) = rows
                && holds(&rows)
            {
                return rows;
            }
            let message = next(&mut self.client, SHORT_WAIT);
            self.mirror.apply(&message).unwrap();
        }
    }
}

fn core(bus: &Bus) -> Core {
    let core = Core::start_with(
        &["--modules", "notify"],
        &[("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str())],
    );
    served(&core);
    core
}

fn served(core: &Core) {
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "notify")["server"] == "owned"
    });
}

fn post(ctl: &mut Client, app: &str, summary: &str) {
    ctl.call("notify.post", json!({"app": app, "summary": summary}))
        .unwrap()
        .unwrap();
}

fn choose(ui: &mut Client, verb: &str, args: Value) {
    ui.call(verb, args).unwrap().unwrap();
}

fn listed(core: &Core, topic: &str) -> usize {
    snap(&core.socket(), topic).as_array().unwrap().len()
}

#[test]
fn settings_changes_the_choices_and_only_core_counts() {
    let bus = Bus::start(BusKind::Session);
    let core = core(&bus);
    let mut settings = core.client(Role::Ctl);
    choose(
        &mut settings,
        "notify.choose",
        json!({"while_sharing": false}),
    );
    choose(&mut settings, "notify.lift", json!({}));
    assert_eq!(snap(&core.socket(), "notify")["while_sharing"], false);
    let counted = settings
        .call("notify.count", json!({"key": "a", "name": "A"}))
        .unwrap();
    assert!(counted.is_err());
}

#[test]
fn an_apps_choice_and_its_count_are_kept_over_a_restart() {
    let bus = Bus::start(BusKind::Session);
    let mut core = core(&bus);
    let mut page = AppsPage::opened(&core);
    let mut ctl = core.client(Role::Ctl);
    let mut ui = core.client(Role::Ui);
    for summary in ["one", "two"] {
        post(&mut ctl, "Chat", summary);
    }
    post(&mut ctl, "Mail", "one");
    let rows = page.until(|rows| rows.len() == 2 && rows[0]["count"] == 2);
    let names: Vec<&Value> = rows.iter().map(|row| &row["name"]).collect();
    assert_eq!(names, ["Chat", "Mail"], "the busiest first");
    assert_eq!(rows[0]["id"], "name:chat");

    choose(
        &mut ui,
        "notify.app",
        json!({"key": "name:chat", "level": "off"}),
    );
    page.until(|rows| rows[0]["level"] == "off");
    let before = listed(&core, "notify.list");
    post(&mut ctl, "Chat", "three");
    page.until(|rows| rows[0]["count"] == 3);
    assert_eq!(listed(&core, "notify.list"), before, "Off is nowhere");

    choose(
        &mut ui,
        "notify.app",
        json!({"key": "name:chat", "sound": false}),
    );
    drop((page, ctl, ui));
    core.restart();
    served(&core);
    let mut page = AppsPage::opened(&core);
    let rows = page.until(|rows| !rows.is_empty());
    assert_eq!(
        (&rows[0]["id"], &rows[0]["level"], &rows[0]["count"]),
        (&json!("name:chat"), &json!("off"), &json!(3))
    );
    post(&mut core.client(Role::Ctl), "Chat", "four");
    assert_eq!(listed(&core, "notify.list"), 0);
}

#[test]
fn an_answered_choice_is_on_disk_and_one_that_cannot_be_saved_says_so() {
    let bus = Bus::start(BusKind::Session);
    let core = core(&bus);
    let mut ui = core.client(Role::Ui);
    let folder = core.dir.join("state/mars");
    let saved = || fs::read_to_string(folder.join("notifications.json")).unwrap();
    let off = |key: &str| json!({"key": key, "level": "off"});
    for key in ["name:one", "name:two", "name:three"] {
        choose(&mut ui, "notify.app", off(key));
        assert!(saved().contains(key), "{key} was answered and is kept");
    }

    let before = saved();
    fs::set_permissions(&folder, Permissions::from_mode(0o555)).unwrap();
    let refused = ui.call("notify.app", off("name:four")).unwrap();
    let dnd = ui.call("notify.dnd", json!({"on": true})).unwrap();
    let dismissed = ui.call("notify.dismiss_all", json!({})).unwrap();
    let lasts = snap(&core.socket(), "notify")["dnd"] == true;
    fs::set_permissions(&folder, Permissions::from_mode(0o755)).unwrap();
    let words = refused.unwrap_err().to_string();
    assert!(words.contains("so this lasts until you restart"), "{words}");
    assert!(dnd.is_err());
    assert!(dismissed.is_ok(), "nothing to save, nothing to fail");
    assert!(lasts, "it is in effect all the same");
    assert_eq!(saved(), before);

    choose(&mut ui, "notify.app", off("name:five"));
    for key in ["name:four", "name:five"] {
        assert!(saved().contains(key), "the next save has all of it");
    }
}

#[test]
fn quiet_times_are_kept_in_the_settings_file() {
    let bus = Bus::start(BusKind::Session);
    let mut core = core(&bus);
    let mut ui = core.client(Role::Ui);
    let night = json!({"night": true, "night_days": ["fri", "sat"], "night_from": "23:30"});
    choose(&mut ui, "notify.choose", night);
    choose(&mut ui, "notify.choose", json!({"while_sharing": false}));
    let wrong = ui
        .call("notify.choose", json!({"night_from": "07:00"}))
        .unwrap();
    assert!(wrong.is_err(), "a night that starts as it ends");
    drop(ui);
    core.restart();
    served(&core);
    let state = snap(&core.socket(), "notify");
    assert_eq!(state["while_sharing"], false);
    assert_eq!(
        state["night"],
        json!({"on": true, "days": ["fri", "sat"], "from": "23:30", "to": "07:00"})
    );
}

#[test]
fn an_unreadable_state_file_mutes_nothing() {
    let bus = Bus::start(BusKind::Session);
    let mut core = core(&bus);
    core.stop();
    let folder = core.dir.join("state/mars");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("notifications.json"), "{\"dnd\": tr").unwrap();
    core.restart();
    served(&core);
    post(&mut core.client(Role::Ctl), "Chat", "one");
    eventually(SHORT_WAIT, || listed(&core, "notify.toasts") == 1);
}

#[test]
fn the_apps_are_listed_only_while_someone_looks() {
    let bus = Bus::start(BusKind::Session);
    let core = core(&bus);
    let mut ctl = core.client(Role::Ctl);
    post(&mut ctl, "Chat", "one");
    std::thread::sleep(STAYS_UNSAID_FOR);
    assert!(!published(&core.socket(), APPS));
    AppsPage::opened(&core).until(|rows| rows.len() == 1);
}

#[test]
fn turn_off_for_now_ends_do_not_disturb_never_and_until_morning_is_eight() {
    let bus = Bus::start(BusKind::Session);
    let core = core(&bus);
    let mut ui = core.client(Role::Ui);
    choose(
        &mut ui,
        "notify.dnd",
        json!({"on": true, "until": "morning"}),
    );
    let told = snap(&core.socket(), "notify");
    assert_eq!(told["dnd_for"], "morning");
    let until = told["dnd_until"].as_i64().unwrap();
    let morning = jiff::Timestamp::from_second(until)
        .unwrap()
        .to_zoned(jiff::tz::TimeZone::system());
    assert_eq!((morning.hour(), morning.minute()), (8, 0));
    choose(&mut ui, "notify.lift", json!({}));
    assert_eq!(snap(&core.socket(), "notify")["dnd"], true);
}
