#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::env;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use common::Bus;
use common::BusKind;
use common::Core;
use common::calls;
use common::eventually;
use common::game::Desk;
use common::game::a_game;
use common::game::another_window;
use common::logging_script;
use common::snap;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::Value;
use serde_json::json;

const SOON: Duration = Duration::from_secs(3);
const QUIET_SETTLES_WITHIN: Duration = Duration::from_secs(8);
const CRITICAL: i64 = 2;
const SAME_SOUND_DROPPED_WITHIN: Duration = Duration::from_millis(200);
const MARS_SOUNDS: &str = include_str!("../../../../../theme/sounds/mars-belen.toml");

struct Table {
    desk: Desk,
    _bus: Bus,
    bin: PathBuf,
    core: Core,
}

impl Table {
    fn new(name: &str) -> Table {
        let desk = Desk::new(name);
        let bus = Bus::start(BusKind::Session);
        let bin = desk.root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        logging_script(&bin, "pw-play", "");
        let path = format!("{}:{}", bin.display(), env::var("PATH").unwrap_or_default());
        let state = desk.root.join("state");
        let prefix = desk.root.join("prefix");
        let sounds = prefix.join("share/mars/theme/sounds");
        fs::create_dir_all(&sounds).unwrap();
        fs::write(sounds.join("mars-belen.toml"), MARS_SOUNDS).unwrap();
        let core = desk.core(
            "hypr,gamemode,notify,sounds",
            &[],
            &[
                ("MARS_PREFIX", prefix.to_str().unwrap()),
                ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
                ("XDG_STATE_HOME", state.to_str().unwrap()),
                ("PATH", path.as_str()),
            ],
        );
        eventually(SOON, || snap(&core.socket(), "notify")["server"] == "owned");
        eventually(SOON, || snap(&core.socket(), "gamemode")["on"] == false);
        Table {
            desk,
            _bus: bus,
            bin,
            core,
        }
    }

    fn summaries(&self, topic: &str) -> Vec<String> {
        let rows = snap(&self.core.socket(), topic);
        rows.as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["summary"].as_str().map(String::from))
            .collect()
    }

    fn toast_ids(&self) -> Vec<u64> {
        snap(&self.core.socket(), "notify.toasts")
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap().parse().unwrap())
            .collect()
    }

    fn toasted(&self) -> usize {
        self.toast_ids().len()
    }

    fn sounds_played(&self) -> usize {
        calls(&self.bin)
            .iter()
            .filter(|call| call.starts_with("pw-play"))
            .count()
    }

    fn dnd_file(&self) -> PathBuf {
        self.desk.root.join("state/mars/notifications.json")
    }

    fn a_game_holds(&self) -> bool {
        snap(&self.core.socket(), "gamemode")["holds_notifications"] == true
    }

    fn notify_state(&self) -> Value {
        snap(&self.core.socket(), "notify")
    }
}

fn post(ctl: &mut Client, summary: &str, urgency: i64) -> u64 {
    post_from("Test", ctl, summary, urgency)
}

fn post_from(app: &str, ctl: &mut Client, summary: &str, urgency: i64) -> u64 {
    let posted = ctl
        .call(
            "notify.post",
            json!({"app": app, "summary": summary, "urgency": urgency}),
        )
        .unwrap()
        .unwrap();
    posted["id"].as_u64().unwrap()
}

#[test]
fn a_game_holds_new_notes_without_being_do_not_disturb() {
    let table = Table::new("holds");
    let mut ctl = table.core.client(Role::Ctl);
    let before = table.notify_state();
    assert_eq!(before["dnd"], false);

    post(&mut ctl, "before the game", 1);
    eventually(SOON, || table.toasted() == 1);
    eventually(SOON, || table.sounds_played() == 1);

    table.desk.focus(a_game("Half-Life"));
    eventually(SOON, || table.a_game_holds());

    thread::sleep(SAME_SOUND_DROPPED_WITHIN);
    let held = post(&mut ctl, "during the game", 1);
    eventually(SOON, || {
        table.summaries("notify.list") == ["during the game", "before the game"]
    });
    assert_eq!(table.toasted(), 1, "only the toast from before is up");
    assert!(
        !table.toast_ids().contains(&held),
        "the held note has no toast"
    );
    assert_eq!(table.sounds_played(), 1, "and it made no sound");

    post(&mut ctl, "says it is urgent", CRITICAL);
    eventually(SOON, || table.summaries("notify.list").len() == 3);
    assert_eq!(
        table.toasted(),
        1,
        "an app can't get through by being urgent"
    );
    assert_eq!(
        table.notify_state()["quiet"],
        json!({"holds": ["game"], "waiting": 2})
    );

    assert_eq!(table.notify_state()["dnd"], false);
    assert_eq!(table.notify_state()["dnd_from"], before["dnd_from"]);
    assert!(!table.dnd_file().exists(), "no DND file was written");

    table.desk.focus(another_window());
    eventually(SOON, || !table.a_game_holds());
    assert_eq!(
        table.summaries("notify.list").len(),
        3,
        "nothing is replayed, nothing is lost"
    );
    assert!(table.toasted() <= 1, "nothing is replayed as a toast");
    eventually(QUIET_SETTLES_WITHIN, || {
        table.notify_state()["missed"]["text"] == "2 notifications while you played"
    });

    thread::sleep(SAME_SOUND_DROPPED_WITHIN);
    post_from("Another", &mut ctl, "after the game", 1);
    eventually(SOON, || {
        table.summaries("notify.list")[0] == "after the game" && table.toasted() >= 1
    });
    eventually(SOON, || {
        table.sounds_played() == 2 || {
            eprintln!("{:?}", calls(&table.bin));
            false
        }
    });
    assert_eq!(table.notify_state()["dnd"], false);
    assert!(!table.dnd_file().exists());
}

#[test]
fn a_restarted_core_holds_notes_for_a_game_already_on() {
    let mut table = Table::new("restart");
    table.desk.focus(a_game("Half-Life"));
    eventually(SOON, || table.a_game_holds());
    table.core.restart();
    eventually(SOON, || {
        snap(&table.core.socket(), "notify")["server"] == "owned"
    });
    eventually(SOON, || table.a_game_holds());
    let mut ctl = table.core.client(Role::Ctl);
    post(&mut ctl, "late", 1);
    eventually(SOON, || table.summaries("notify.list") == ["late"]);
    assert_eq!(table.toasted(), 0);
    assert_eq!(table.notify_state()["dnd"], false);
}

#[test]
fn turning_the_switch_off_lets_notes_toast_during_a_game() {
    let table = Table::new("switch");
    let mut ui = table.core.client(Role::Ui);
    ui.call("gamemode.set", json!({"hold_notifications": false}))
        .unwrap()
        .unwrap();
    table.desk.focus(a_game("Half-Life"));
    eventually(SOON, || {
        snap(&table.core.socket(), "gamemode")["on"] == true
    });
    let mut ctl = table.core.client(Role::Ctl);
    post(&mut ctl, "plays on", 1);
    eventually(SOON, || table.toasted() == 1);
}
