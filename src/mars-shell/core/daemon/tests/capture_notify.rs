#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::collections::HashMap;
use std::fs;
use std::process;
use std::time::{Duration, Instant};

use common::{Bus, BusKind, Core, eventually, game::Desk, snap};
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::{Value, json};
use zbus::zvariant;

const SOON: Duration = Duration::from_secs(5);
const A_SHARE_IS_OVER_WITHIN: Duration = Duration::from_secs(12);
const STARTED_FIELD_AFTER_NAME: usize = 19;
const SHARE_STARTS: &str = "marscapture>>start,1,Meet,monitor,DP-1";
const SHARE_GOES_ON: &str = "start,1,Meet,monitor,DP-1";
const LOOKING_TAKES: Duration = Duration::from_millis(1500);
const LONGER_THAN_ANYONE_WAITS: Duration = Duration::from_secs(10);
const NAME: &str = "org.mars.DevNotifications";
const PATH: &str = "/org/freedesktop/Notifications";
const IFACE: &str = "org.freedesktop.Notifications";
const DEFAULT_TIMEOUT: i32 = -1;
const SHARE_ENDS: &str = "marscapture>>stop,1";

struct Meeting {
    bus: Bus,
    core: Core,
    ctl: Client,
    desk: Desk,
}

impl Meeting {
    fn new(name: &str) -> Meeting {
        let desk = Desk::new(name);
        let bus = Bus::start(BusKind::Session);
        let state = desk.root.join("state");
        let core = desk.core(
            "capture,notify,launcher",
            &[],
            &[
                ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
                ("XDG_STATE_HOME", state.to_str().unwrap()),
            ],
        );
        eventually(SOON, || snap(&core.socket(), "notify")["server"] == "owned");
        let ctl = core.client(Role::Ctl);
        Meeting {
            bus,
            core,
            ctl,
            desk,
        }
    }

    fn says(&mut self, verb: &str, args: Value) {
        self.ctl.call(verb, args).unwrap().unwrap();
    }

    fn post(&mut self, app: &str, body: &str) {
        self.says(
            "notify.post",
            json!({"app": app, "summary": "Alice", "body": body, "urgency": 1}),
        );
    }

    fn quiet(&self) -> Value {
        snap(&self.core.socket(), "notify")["quiet"].clone()
    }

    fn toasts(&self) -> Vec<Value> {
        snap(&self.core.socket(), "notify.toasts")
            .as_array()
            .unwrap()
            .clone()
    }

    fn shown(&self) -> Vec<String> {
        let toasts = self.toasts();
        let listed = snap(&self.core.socket(), "notify.list");
        let listed = listed.as_array().unwrap();
        let whole = |toast: &Value| {
            let kept = listed.iter().find(|note| note["id"] == toast["id"]);
            let row = toast.get("summary").or(kept.map(|note| &note["summary"]));
            row.unwrap().as_str().unwrap().to_string()
        };
        toasts.iter().map(whole).collect()
    }

    fn hears_of_the_battery(&self) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let hints = HashMap::from([
            ("x-mars-own", zvariant::Value::from(true)),
            ("urgency", zvariant::Value::from(2_u8)),
        ]);
        let no_actions: [&str; 0] = [];
        let body = (
            "Power",
            0_u32,
            "",
            "Battery low",
            "Plug in",
            &no_actions[..],
            hints,
            DEFAULT_TIMEOUT,
        );
        runtime.block_on(async {
            zbus::connection::Builder::address(self.bus.address.as_str())
                .unwrap()
                .build()
                .await
                .unwrap()
                .call_method(Some(NAME), PATH, Some(IFACE), "Notify", &body)
                .await
                .unwrap();
        });
    }

    fn starts_sharing(&self) {
        self.desk.hypr_says(SHARE_STARTS);
        eventually(SOON, || self.quiet()["holds"] == json!(["sharing"]));
    }
}

#[test]
fn a_share_holds_every_note_and_says_once_how_many_came() {
    let mut meeting = Meeting::new("meeting");
    meeting.starts_sharing();
    meeting.post("Chat", "about lunch");
    meeting.post("Chat", "about dinner");
    eventually(SOON, || meeting.quiet()["waiting"] == 2);
    assert!(meeting.toasts().is_empty());

    meeting.desk.hypr_says(SHARE_ENDS);
    eventually(SOON, || meeting.quiet().is_null());
    eventually(A_SHARE_IS_OVER_WITHIN, || {
        snap(&meeting.core.socket(), "notify")["missed"]["text"]
            == "2 notifications while you shared your screen"
    });
    assert!(meeting.toasts().is_empty(), "one line, never a flood");
}

#[test]
fn what_still_pops_up_in_a_share_never_carries_its_words() {
    let mut meeting = Meeting::new("stripped");
    meeting.post("Chat", "before");
    meeting.says("notify.app", json!({"key": "name:chat", "in_quiet": true}));
    meeting.starts_sharing();
    meeting.post("Chat", "a secret");
    eventually(SOON, || !meeting.toasts().is_empty());
    let shown = Value::from(meeting.toasts());
    assert_eq!(shown[0]["app"], "Chat");
    assert_eq!(shown[0]["summary"], "New notification");
    assert!(!shown.to_string().contains("secret"));
    assert!(!shown.to_string().contains("Alice"));
    let listed = snap(&meeting.core.socket(), "notify.list");
    assert_eq!(listed[0]["body"], "a secret", "the panel has it all");
}

#[test]
fn a_core_that_starts_in_a_share_shows_no_words_before_it_has_looked() {
    let mut meeting = Meeting::new("restarted");
    meeting.post("Chat", "before");
    meeting.says("notify.app", json!({"key": "name:chat", "in_quiet": true}));
    meeting.starts_sharing();
    meeting.desk.lists_shares(SHARE_GOES_ON, LOOKING_TAKES);

    meeting.core.restart();
    meeting.ctl = meeting.core.client(Role::Ctl);
    let started = Instant::now();
    meeting.post("Chat", "a secret");
    meeting.hears_of_the_battery();
    eventually(LOOKING_TAKES, || meeting.shown() == ["Battery low"]);
    assert!(started.elapsed() < LOOKING_TAKES, "our own never waits");

    eventually(SOON, || {
        let toasts = Value::from(meeting.toasts());
        assert!(!toasts.to_string().contains("secret"), "{toasts}");
        toasts.to_string().contains("New notification")
    });
    assert_eq!(meeting.quiet()["holds"], json!(["sharing"]));
}

#[test]
fn a_reminder_on_a_shared_screen_keeps_what_was_typed_to_itself() {
    let mut meeting = Meeting::new("typed");
    let timers = meeting.core.dir.join("state/mars/timers.json");
    let rings = json!([{"id": "abc", "due": 1.0, "kind": "reminder", "label": "call Alice",
                        "length": 0, "set": 0, "ringing": true}]);
    fs::create_dir_all(timers.parent().unwrap()).unwrap();
    fs::write(&timers, rings.to_string()).unwrap();
    meeting.desk.lists_shares(SHARE_GOES_ON, Duration::ZERO);
    meeting.core.restart();
    eventually(SOON, || {
        meeting.quiet()["holds"] == json!(["sharing"]) && meeting.toasts().len() == 1
    });
    let toast = meeting.toasts().remove(0);
    assert_eq!(toast["summary"], "Reminder");
    assert_eq!(toast["actions"], json!([["snooze", "Snooze 5 min"]]));
    assert!(!toast.to_string().contains("Alice"), "{toast}");
    let listed = snap(&meeting.core.socket(), "notify.list");
    assert_eq!(listed[0]["summary"], "call Alice");
}

#[test]
fn a_core_nobody_tells_about_the_screen_shows_notes_after_a_moment() {
    let mut meeting = Meeting::new("silent-plugin");
    meeting.desk.lists_shares("", LONGER_THAN_ANYONE_WAITS);
    meeting.core.restart();
    meeting.ctl = meeting.core.client(Role::Ctl);
    meeting.post("Chat", "about lunch");
    assert!(meeting.toasts().is_empty());
    eventually(SOON, || meeting.shown() == ["Alice"]);
}

#[test]
fn turned_off_for_now_a_second_app_that_shares_is_quiet_again() {
    let mut meeting = Meeting::new("lifted");
    meeting.starts_sharing();
    meeting.says("notify.lift", json!({}));
    eventually(SOON, || meeting.quiet().is_null());
    meeting.post("Chat", "shown again");
    eventually(SOON, || meeting.toasts().len() == 1);

    let this_test = process::id();
    let since = started(this_test);
    meeting.desk.hypr_says(&format!(
        "marscapture>>start,2,{this_test},{since},0,monitor,DP-1"
    ));
    eventually(SOON, || meeting.quiet()["holds"] == json!(["sharing"]));
}

fn started(pid: u32) -> u64 {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let after_name = stat.rsplit_once(')').unwrap().1;
    after_name
        .split_whitespace()
        .nth(STARTED_FIELD_AFTER_NAME)
        .unwrap()
        .parse()
        .unwrap()
}
