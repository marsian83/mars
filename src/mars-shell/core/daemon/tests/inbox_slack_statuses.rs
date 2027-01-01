#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use common::demo::{Follow, Home, MethodCall, SLACK, Setup};
use common::{Core, eventually};
use mars_core_proto::Role;
use serde_json::{Value, json};

const OWN_VIEW: &str = "inbox.chats/Slack";
const ME: &str = "inbox.me/Slack";
const FRANK: &str = "inbox.chat/Slack/D0FRANK";
const FRANK_MARKS: &str = "inbox.chat_marks/Slack/D0FRANK";
const ASK: &str = "inbox.pause_ask";
const NOTES: &str = "notify.list";
const SERVICES: &str = "inbox.services";
const WATCHED_ON_SCREEN: &str = r#"(["U0ALICE", "U0FRANK"],)"#;
const PAUSED_A_DAY: &str = "(uint32 1440,)";
const RESUMED: &str = "(uint32 0,)";
const HOUR: i64 = 3600;
const SETTLES: Duration = Duration::from_secs(5);

fn times_told(calls: &[MethodCall], member: &str, args: &str) -> usize {
    calls
        .iter()
        .filter(|c| c.member == member && c.args == args)
        .count()
}

fn told_with(calls: &[MethodCall], member: &str, holds: impl Fn(&str) -> bool) -> bool {
    calls.iter().any(|c| c.member == member && holds(&c.args))
}

fn ok(ui: &mut Follow, verb: &str, args: Value) -> Value {
    ui.client
        .call(verb, args)
        .unwrap()
        .unwrap_or_else(|e| panic!("{verb}: {e:?}"))
}

fn people_on_screen_get_marks(ui: &mut Follow, setup: &Setup) {
    ui.until(10, "marks", |f| {
        f.row(OWN_VIEW, "Slack/D0FRANK")["mark"] == "away"
            && f.row(OWN_VIEW, "Slack/D0ALICE")["mark"] == "active"
    });
    eventually(SETTLES, || {
        times_told(&setup.calls(), "Watch", WATCHED_ON_SCREEN) == 1
    });
    let frank = ui.row(OWN_VIEW, "Slack/D0FRANK");
    assert_eq!(frank["status_emoji"], "");
    assert!(
        frank["status_emoji_file"]
            .as_str()
            .unwrap()
            .ends_with("shipit.png")
    );
    assert_eq!(ui.row(OWN_VIEW, "Slack/C0GENERAL").get("mark"), None);
    let you = &ui.get(OWN_VIEW)[0];
    assert_eq!(
        (&you["id"], &you["type"], &you["mark"]),
        (&json!("#me"), &json!("me"), &json!("active"))
    );
}

fn a_change_moves_the_mark_in_place(ui: &mut Follow, setup: &Setup) {
    setup.demo_does("alice-away");
    ui.until(5, "away and paused", |f| {
        f.row(OWN_VIEW, "Slack/D0ALICE")["mark"] == "away-paused"
    });
}

fn the_open_chat_says_the_status(ui: &mut Follow, setup: &Setup) {
    ui.client.sub(&[FRANK]).unwrap().unwrap();
    ui.until(5, "the head line", |f| f.get(FRANK)["mark"] == "away");
    let line = ui.get(FRANK)["status_line"].as_str().unwrap().to_string();
    assert!(line.starts_with("In a meeting until "), "{line}");
    let details = ok(
        ui,
        "inbox.chat_info",
        json!({"service": "Slack", "chat": "D0FRANK"}),
    );
    assert_eq!(details["lengths"], json!([]));
    let members = details["members"].as_array().unwrap();
    let grace = members.iter().find(|m| m["id"] == "U0GRACE").unwrap();
    assert!(grace.get("mark").is_some(), "{grace}");
    std::thread::sleep(Duration::from_secs(2));
    assert!(!told_with(&setup.calls(), "Watch", |args| args.contains("U0GRACE")));
    ui.client.sub(&[FRANK_MARKS]).unwrap().unwrap();
    ui.until(5, "the members' marks", |f| {
        f.get(FRANK_MARKS)["marks"]["U0GRACE"]["mark"] == "active-paused"
    });
    assert!(told_with(&setup.calls(), "Watch", |args| args.contains("U0GRACE")));
    ui.client.unsub(&[FRANK_MARKS, FRANK]).unwrap();
    eventually(SETTLES, || {
        times_told(&setup.calls(), "Watch", WATCHED_ON_SCREEN) == 2
    });
}

fn your_own_status_is_set(ui: &mut Follow, setup: &Setup) {
    ui.client.sub(&[ME]).unwrap().unwrap();
    ui.until(5, "the choices", |f| {
        f.get(ME)["choices"][1]["emoji_file"]
            .as_str()
            .is_some_and(|file| file.ends_with("shipit.png"))
    });
    assert_eq!(ui.get(ME)["clear_after"].as_array().unwrap().len(), 6);
    ok(
        ui,
        "inbox.set_status",
        json!({"service": "Slack", "emoji": "🌴", "text": "Away", "ends": "today"}),
    );
    ui.until(5, "the status", |f| {
        f.get(ME)["text"] == "Away"
            && f.get(ME)["until_line"]
                .as_str()
                .is_some_and(|line| line.starts_with("until "))
    });
    ok(
        ui,
        "inbox.pause",
        json!({"service": "Slack", "minutes": 30}),
    );
    ui.until(5, "paused", |f| f.get(ME)["mark"] == "active-paused");
    ok(
        ui,
        "inbox.set_presence",
        json!({"service": "Slack", "away": true, "all": true}),
    );
    ui.until(5, "away", |f| f.get(ME)["away_by_hand"] == true);
    ui.until(5, "the you row follows", |f| {
        f.get(OWN_VIEW)[0]["mark"] == "away-paused"
    });
    assert_eq!(times_told(&setup.calls(), "SetPresence", "(true,)"), 1);
    let refused = ui
        .client
        .call("inbox.pause", json!({"service": "WhatsApp", "minutes": 30}))
        .unwrap();
    assert_eq!(refused.unwrap_err().code, "unavailable");
}

fn nothing_on_screen_watches_nobody(ui: &mut Follow, setup: &Setup) {
    ui.client.unsub(&[OWN_VIEW, ME]).unwrap();
    eventually(SETTLES, || {
        told_with(&setup.calls(), "Watch", |args| !args.contains("U0"))
    });
}

#[test]
fn slack_marks_follow_the_people_on_screen() {
    let setup = Setup::with(SLACK);
    let home = Home::new("statuses");
    let core = home.core(&setup, false);
    let mut ui = Follow::new(&core, Role::Ui, &[OWN_VIEW]);
    people_on_screen_get_marks(&mut ui, &setup);
    a_change_moves_the_mark_in_place(&mut ui, &setup);
    the_open_chat_says_the_status(&mut ui, &setup);
    your_own_status_is_set(&mut ui, &setup);
    nothing_on_screen_watches_nobody(&mut ui, &setup);
}

fn asked_toast(ui: &Follow) -> Option<String> {
    ui.get(NOTES).as_array()?.iter().find_map(|note| {
        (note["app"] == "Inbox" && note["critical"] == true)
            .then(|| note["id"].as_str().unwrap().to_string())
    })
}

fn a_key_asks_with_a_toast(ui: &mut Follow, setup: &Setup) {
    ok(ui, "notify.dnd", json!({"on": true}));
    ui.until(5, "the ask", |f| {
        f.get(ASK)["asking"] == true && f.get(ASK)["where"] == "toast"
    });
    assert_eq!(ui.get(ASK)["workspaces"][0]["title"], "Made-up Works");
    ui.until(5, "the toast", |f| asked_toast(f).is_some());
    let id = asked_toast(ui).unwrap();
    let actions = ui.row(NOTES, &id)["actions"].clone();
    assert_eq!(
        actions,
        json!([
            ["pause", "Pause Slack too"],
            ["leave", "Not now"],
            ["remember", "Remember my choice"]
        ])
    );
    let spoofed = ui
        .client
        .call("inbox.pause_toast", json!({"id": id, "key": "pause"}))
        .unwrap();
    assert_eq!(spoofed.unwrap_err().code, "unknown");
    ok(ui, "notify.invoke", json!({"id": id, "key": "pause"}));
    ui.until(5, "answered", |f| f.get(ASK)["asking"] == false);
    ok(ui, "notify.dnd", json!({"on": false}));
    eventually(SETTLES, || {
        times_told(&setup.calls(), "PauseNotifications", RESUMED) == 1
    });
    assert_eq!(
        times_told(&setup.calls(), "PauseNotifications", PAUSED_A_DAY),
        1
    );
}

fn the_center_asks_under_its_button(ui: &mut Follow, setup: &Setup, home: &Home) {
    ok(ui, "notify.dnd", json!({"on": true, "from": "center"}));
    ui.until(5, "the ask", |f| f.get(ASK)["where"] == "center");
    let answer = json!({"answers": [{"service": "Slack", "pause": false}], "remember": true});
    ok(ui, "inbox.pause_answer", answer);
    ui.until(5, "answered", |f| f.get(ASK)["asking"] == false);
    eventually(SETTLES, || {
        home.saved_inbox()["pause_with_dnd"] == json!({"Slack": false})
    });
    ok(ui, "notify.dnd", json!({"on": false}));
    ok(ui, "notify.dnd", json!({"on": true, "from": "center"}));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(ui.get(ASK)["asking"], false);
    let refused = ui
        .client
        .call("inbox.pause_answer", answer_for_slack())
        .unwrap();
    assert_eq!(refused.unwrap_err().code, "not_found");
    assert_eq!(
        times_told(&setup.calls(), "PauseNotifications", PAUSED_A_DAY),
        1
    );
}

fn answer_for_slack() -> Value {
    json!({"answers": [{"service": "Slack", "pause": true}], "remember": true})
}

#[test]
fn dnd_asks_to_pause_slack_and_undoes_only_its_own() {
    let setup = Setup::with(SLACK);
    let home = Home::new("dnd");
    let core = home.core_of(&setup, "inbox,notify", false);
    let mut ui = Follow::new(&core, Role::Ui, &[ASK, NOTES, SERVICES]);
    ui.until(10, "connected", |f| {
        f.row(SERVICES, "Slack")["state"] == "connected"
    });
    a_key_asks_with_a_toast(&mut ui, &setup);
    the_center_asks_under_its_button(&mut ui, &setup, &home);
}

#[test]
fn a_dev_core_shows_marks_and_pauses_nothing() {
    let mut setup = Setup::with(SLACK);
    let home = Home::new("dnd-observing");
    let core = home.core_of(&setup, "inbox,notify", true);
    let mut ui = Follow::new(&core, Role::Ui, &[OWN_VIEW, ASK]);
    ui.until(10, "marks", |f| {
        f.row(OWN_VIEW, "Slack/D0FRANK")["mark"] == "away"
    });
    ok(&mut ui, "notify.dnd", json!({"on": true, "from": "center"}));
    ui.until(5, "the ask", |f| f.get(ASK)["where"] == "center");
    ok(&mut ui, "inbox.pause_answer", answer_for_slack());
    ui.until(5, "answered", |f| f.get(ASK)["asking"] == false);
    ok(&mut ui, "notify.dnd", json!({"on": false}));
    let refused = ui
        .client
        .call("inbox.pause", json!({"service": "Slack", "minutes": 30}))
        .unwrap();
    assert_eq!(refused.unwrap_err().code, "denied");
    let calls = setup.stop_demo_and_take_calls();
    let acted: Vec<&str> = calls
        .iter()
        .map(|c| c.member.as_str())
        .filter(|m| ["Watch", "PauseNotifications", "SetPresence", "SetStatus"].contains(m))
        .collect();
    assert!(acted.is_empty(), "{acted:?}");
    assert!(calls.iter().any(|c| c.member == "Availability"));
    assert_eq!(home.saved_inbox(), Value::Null);
}

#[test]
fn a_pause_left_from_before_a_restart_is_undone() {
    let setup = Setup::with(SLACK);
    let home = Home::new("dnd-restored");
    let state = home.dir.join(".local/state/mars");
    std::fs::create_dir_all(&state).unwrap();
    let left = json!({"hidden_in_all": [], "pause_with_dnd": {},
                      "paused_for_dnd": {"Slack": {"until": 4_000_000_000_i64, "seen": false,
                                                   "given_up": false}}});
    std::fs::write(state.join("inbox.json"), left.to_string()).unwrap();
    let core = home.core_of(&setup, "inbox,notify", false);
    let _ui = Follow::new(&core, Role::Ui, &[ASK]);
    eventually(Duration::from_secs(10), || {
        times_told(&setup.calls(), "PauseNotifications", RESUMED) == 1
    });
    eventually(SETTLES, || {
        home.saved_inbox()["paused_for_dnd"] == json!({})
    });
}

fn now_s() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    i64::try_from(since.as_secs()).unwrap()
}

fn paused_until(home: &Home) -> i64 {
    home.saved_inbox()["paused_for_dnd"]["Slack"]["until"]
        .as_i64()
        .unwrap()
}

fn core_with_dnd_on_and_a_pause_that_ends_in_six_hours(setup: &Setup, home: &Home) -> Core {
    setup.demo_does("paused-6h");
    let mut core = home.core_of(setup, "inbox,notify", false);
    core.stop();
    let state = home.dir.join(".local/state/mars");
    std::fs::create_dir_all(&state).unwrap();
    let paused = json!({"hidden_in_all": [], "pause_with_dnd": {"Slack": true},
                        "paused_for_dnd": {"Slack": {"until": now_s() + 6 * HOUR, "seen": true,
                                                     "given_up": false}}});
    std::fs::write(state.join("inbox.json"), paused.to_string()).unwrap();
    let notify_state = core.dir.join("state/mars");
    std::fs::create_dir_all(&notify_state).unwrap();
    let dnd = json!({"dnd": true});
    std::fs::write(notify_state.join("notifications.json"), dnd.to_string()).unwrap();
    core.restart();
    core
}

#[test]
fn a_pause_near_its_end_is_made_longer_once_while_dnd_stays_on() {
    let setup = Setup::with(SLACK);
    let home = Home::new("dnd-renewed");
    let core = core_with_dnd_on_and_a_pause_that_ends_in_six_hours(&setup, &home);
    let _ui = Follow::new(&core, Role::Ui, &[ASK]);
    eventually(SETTLES, || paused_until(&home) > now_s() + 23 * HOUR);
    std::thread::sleep(Duration::from_millis(500));
    let calls = setup.calls();
    assert_eq!(times_told(&calls, "PauseNotifications", PAUSED_A_DAY), 1);
    assert_eq!(times_told(&calls, "PauseNotifications", RESUMED), 0);
}

#[test]
fn a_pause_that_could_not_be_made_longer_still_ends_with_dnd() {
    let setup = Setup::with(SLACK);
    let home = Home::new("dnd-not-renewed");
    setup.demo_does("refuse-a-pause");
    let core = core_with_dnd_on_and_a_pause_that_ends_in_six_hours(&setup, &home);
    let mut ui = Follow::new(&core, Role::Ui, &[ASK]);
    eventually(SETTLES, || {
        times_told(&setup.calls(), "PauseNotifications", PAUSED_A_DAY) == 1
    });
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        times_told(&setup.calls(), "PauseNotifications", PAUSED_A_DAY),
        1
    );
    assert!(paused_until(&home) < now_s() + 7 * HOUR);
    ok(&mut ui, "notify.dnd", json!({"on": false}));
    eventually(SETTLES, || {
        times_told(&setup.calls(), "PauseNotifications", RESUMED) == 1
    });
}
