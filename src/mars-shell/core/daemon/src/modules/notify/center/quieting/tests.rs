use std::time::{Duration, Instant};

use jiff::Zoned;
use serde_json::{Value, json};

use super::super::super::center::{Asking, Center, CloseReason, Out, Post};
use super::super::super::holds::{Game, Hold, Holds, Screens};
use super::super::super::night::Night;
use super::super::super::note::{CRITICAL, NORMAL, Note, Sound};
use super::super::super::origin::{Origin, Sender};
use super::super::super::quiet::Verdict;
use super::super::super::row::row_without_its_words;
use super::super::super::tests::{arrive, center, note, vpn_post, warning};
use crate::modules::theme::settings_file::NotificationsSetting;

const SETTLED: Duration = Duration::from_secs(6);

fn at(text: &str) -> Zoned {
    format!("{text}[Asia/Kolkata]").parse().expect("a time")
}

fn second(text: &str) -> u64 {
    u64::try_from(at(text).timestamp().as_second()).expect("after 1970")
}

fn from(key: &str) -> Note {
    Note {
        origin: Origin::App(Sender {
            key: key.into(),
            name: key.into(),
            icon: String::new(),
        }),
        ..note(0, NORMAL)
    }
}

fn with_night(night_off_until: Option<u64>) -> Center {
    let night = Night::saved(&NotificationsSetting {
        night: true,
        ..NotificationsSetting::default()
    });
    let mut center = center(false);
    center.rules.holds = Holds::new(false, true, night, night_off_until);
    center
}

fn sharing(live: bool) -> Screens {
    let capture = json!({"apps": [{"key": "meet", "live": live, "picture": false}]});
    Screens::from_topics(Some(&capture), None, None)
}

fn playing(focused: bool) -> Game {
    Game::from_topic(Some(
        &json!({"holds_notifications": focused, "playing": {"id": "70"}}),
    ))
}

fn choose(center: &mut Center, key: &str, choice: &Value) -> Vec<Out> {
    center
        .choose(key, choice, &at("2027-03-03T12:00:00"))
        .expect("a choice")
}

fn pills(out: &[Out]) -> Vec<&str> {
    out.iter()
        .filter_map(|out| match out {
            Out::OsdWords(words) => words.last().map(String::as_str),
            _ => None,
        })
        .collect()
}

fn sounds(out: &[Out]) -> usize {
    out.iter()
        .filter(|out| matches!(out, Out::Sound(_)))
        .count()
}

#[test]
fn a_share_takes_the_toasts_down_and_says_after_it_how_many_came() {
    let t0 = Instant::now();
    let mut center = center(false);
    arrive(&mut center, from("chat"), 0, None, t0);
    center.follow(sharing(true), Game::default(), t0);
    assert_eq!(center.toasts().count(), 0);
    for _ in 0..3 {
        let (_, out) = arrive(&mut center, from("chat"), 0, None, t0);
        assert_eq!(out, []);
    }
    assert_eq!(center.toasts().count(), 0);
    assert_eq!(center.unseen.waiting(), 3);
    center.follow(Screens::default(), Game::default(), t0);
    assert_eq!(center.next_deadline(), Some(t0 + Duration::from_secs(5)));
    let out = center.settle_quiet(t0 + SETTLED);
    assert_eq!(
        pills(&out),
        ["3 notifications while you shared your screen"]
    );
    assert_eq!(center.toasts().count(), 0, "nothing is played back");
}

#[test]
fn a_share_that_stops_and_starts_within_three_seconds_never_lets_one_through() {
    let t0 = Instant::now();
    let mut center = center(false);
    center.follow(sharing(true), Game::default(), t0);
    center.follow(sharing(false), Game::default(), t0);
    let (_, out) = arrive(&mut center, from("chat"), 0, None, t0);
    assert_eq!(out, []);
    center.follow(sharing(true), Game::default(), t0 + Duration::from_secs(2));
    assert_eq!(center.settle_quiet(t0 + SETTLED), []);
    assert_eq!(center.unseen.waiting(), 1);
}

#[test]
fn a_share_whose_program_crashed_ends_like_any_other() {
    let t0 = Instant::now();
    let mut center = center(false);
    center.follow(sharing(true), Game::default(), t0);
    arrive(&mut center, from("chat"), 0, None, t0);
    let nobody = Screens::from_topics(Some(&json!({"apps": []})), None, None);
    center.follow(nobody, Game::default(), t0);
    let (_, out) = arrive(&mut center, from("chat"), 0, None, t0);
    assert_eq!(sounds(&out), 1);
    let out = center.settle_quiet(t0 + SETTLED);
    assert_eq!(pills(&out), ["1 notification while you shared your screen"]);
}

#[test]
fn ten_switches_away_from_a_game_make_no_pill_on_the_way() {
    let mut now = Instant::now();
    let mut center = center(false);
    let mut said = 0;
    for _ in 0..10 {
        center.follow(Screens::default(), playing(true), now);
        arrive(&mut center, from("chat"), 0, None, now);
        now += Duration::from_secs(1);
        center.follow(Screens::default(), playing(false), now);
        now += Duration::from_secs(1);
        said += center.settle_quiet(now).len();
    }
    assert_eq!(said, 0);
    let out = center.settle_quiet(now + SETTLED);
    assert_eq!(pills(&out), ["10 notifications while you played"]);
}

#[test]
fn a_game_leaves_the_toasts_that_are_up() {
    let t0 = Instant::now();
    let mut center = center(false);
    arrive(&mut center, from("chat"), 0, None, t0);
    center.follow(Screens::default(), playing(true), t0);
    assert_eq!(center.toasts().count(), 1);
}

#[test]
fn an_app_let_through_shows_no_words_while_others_see_the_screen() {
    let t0 = Instant::now();
    let mut center = center(false);
    choose(&mut center, "chat", &json!({"in_quiet": true}));
    let secret = Note {
        summary: "Bob".into(),
        body_as_sent: "The code is 4711".into(),
        code: Some("4711".into()),
        picture_file: Some("/bob.png".into()),
        actions_but_default: vec![("reply".into(), "Reply to Bob".into())],
        ..from("chat")
    };
    arrive(&mut center, secret.clone(), 0, None, t0);
    assert!(center.shown().all(|toast| toast.shows_words));
    center.follow(sharing(true), Game::default(), t0);
    let (_, out) = arrive(&mut center, secret, 0, None, t0);
    assert_eq!(center.toasts().count(), 2);
    assert!(center.shown().all(|toast| !toast.shows_words));
    assert_eq!(sounds(&out), 0, "a second one within ten seconds");
    for toast in center.shown() {
        let row = row_without_its_words(&toast.note);
        assert_eq!(row["summary"], "New notification");
        let text = row.to_string();
        for word in ["Bob", "bob", "4711"] {
            assert!(!text.contains(word), "{word} in {text}");
        }
    }
    center.follow(Screens::default(), Game::default(), t0);
    assert!(center.shown().all(|toast| toast.shows_words));
}

#[test]
fn a_call_without_its_words_keeps_its_buttons() {
    let call = Note {
        summary: "Bob".into(),
        is_call: true,
        actions_but_default: vec![("answer".into(), "Answer".into())],
        ..from("inbox/chat")
    };
    let row = row_without_its_words(&call);
    assert_eq!(row["summary"], "Incoming call");
    assert_eq!(row["actions"], json!([["answer", "Answer"]]));
    assert!(!row.to_string().contains("Bob"));
}

#[test]
fn quiet_is_listed_and_off_is_nowhere() {
    let t0 = Instant::now();
    let mut center = center(false);
    center.set_locked(true);
    choose(&mut center, "chat", &json!({"level": "quiet"}));
    choose(&mut center, "shop", &json!({"level": "off"}));
    let urgent = |key: &str| Note {
        urgency: CRITICAL,
        ..from(key)
    };
    let (kept, out) = arrive(&mut center, urgent("chat"), 0, None, t0);
    assert_eq!(out, []);
    let (id, out) = arrive(&mut center, urgent("shop"), 0, None, t0);
    let reason = CloseReason::Expired;
    assert_eq!(out, [Out::Closed { id, reason }]);
    let listed: Vec<u32> = center.history_newest_first.iter().map(|n| n.id).collect();
    assert_eq!(listed, [kept]);
    assert_eq!(center.unseen.waiting(), 0);
    assert_eq!(center.arrived_while_locked().count(), 0);
}

#[test]
fn quieting_an_app_takes_its_toast_down_and_leaves_the_others() {
    let t0 = Instant::now();
    let mut center = center(false);
    arrive(&mut center, from("chat"), 0, None, t0);
    let (other, _) = arrive(&mut center, from("mail"), 0, None, t0);
    choose(
        &mut center,
        "chat",
        &json!({"level": "quiet", "for_s": 3600}),
    );
    let up: Vec<u32> = center.toasts().map(|note| note.id).collect();
    assert_eq!(up, [other]);
    assert_eq!(center.history_newest_first.len(), 2);
}

#[test]
fn a_timed_quiet_that_ended_during_sleep_is_over_at_once() {
    let t0 = Instant::now();
    let mut center = center(false);
    choose(
        &mut center,
        "chat",
        &json!({"level": "quiet", "for_s": 3600}),
    );
    assert_eq!(
        center.next_wall_change(&at("2027-03-03T12:00:00")),
        Some(second("2027-03-03T13:00:00"))
    );
    let out = center.tell_time(&at("2027-03-04T09:00:00"), t0);
    assert_eq!(out, [Out::Save]);
    let (_, out) = arrive(&mut center, from("chat"), 0, None, t0);
    assert_eq!(sounds(&out), 1);
}

#[test]
fn an_app_can_stay_and_can_be_silent() {
    let t0 = Instant::now();
    let mut center = center(false);
    choose(&mut center, "chat", &json!({"sound": false, "stays": true}));
    let (_, out) = arrive(&mut center, from("chat"), 0, None, t0);
    assert_eq!(sounds(&out), 0);
    assert!(!out.contains(&Out::Flash));
    assert_eq!(center.next_deadline(), None);
}

#[test]
fn two_hundred_at_once_make_one_sound_and_one_line() {
    let t0 = Instant::now();
    let mut center = center(false);
    let mut heard = 0;
    for _ in 0..200 {
        heard += sounds(&arrive(&mut center, from("chat"), 0, None, t0).1);
    }
    assert_eq!(heard, 1);
    assert!(center.toasts().count() <= 3);
    center.follow(sharing(true), Game::default(), t0);
    for _ in 0..200 {
        heard += sounds(&arrive(&mut center, from("chat"), 0, None, t0).1);
    }
    center.follow(Screens::default(), Game::default(), t0);
    let out = center.settle_quiet(t0 + SETTLED);
    assert_eq!(heard, 1);
    assert_eq!(
        pills(&out),
        ["50 notifications while you shared your screen"]
    );
}

#[test]
fn a_burst_from_an_app_never_silences_our_warnings() {
    let t0 = Instant::now();
    let mut center = center(false);
    arrive(&mut center, from("chat"), 0, None, t0);
    for _ in 0..3 {
        let (_, out) = arrive(&mut center, warning(), 0, None, t0);
        assert_eq!(
            out,
            [
                Out::Flash,
                Out::Sound(Sound::Event("dialog-warning".into()))
            ]
        );
    }
}

#[test]
fn a_night_that_ends_while_locked_leaves_only_the_line() {
    let t0 = Instant::now();
    let mut center = with_night(None);
    center.tell_time(&at("2027-03-03T23:00:00"), t0);
    center.set_locked(true);
    arrive(&mut center, from("chat"), 0, None, t0);
    center.tell_time(&at("2027-03-04T09:30:00"), t0);
    assert_eq!(center.settle_quiet(t0 + SETTLED), []);
    assert_eq!(center.unseen.missed()["text"], "1 notification overnight");
    center.set_panel_open(true);
    assert_eq!(center.unseen.missed()["count"], 1, "read it first");
    center.set_panel_open(false);
    assert_eq!(center.unseen.missed(), Value::Null);
}

#[test]
fn turned_off_by_hand_there_is_no_pill_but_the_line_stays() {
    let t0 = Instant::now();
    let mut center = with_night(None);
    center.tell_time(&at("2027-03-03T23:00:00"), t0);
    arrive(&mut center, from("chat"), 0, None, t0);
    assert_eq!(center.turn_off_for_now(t0), [Out::Save]);
    assert_eq!(center.settle_quiet(t0 + SETTLED), []);
    assert_eq!(center.unseen.missed()["count"], 1);
    assert_eq!(
        center.saved().night_off_until,
        Some(second("2027-03-04T07:00:00"))
    );
}

#[test]
fn a_restart_in_the_middle_of_a_night_keeps_what_was_chosen() {
    let t0 = Instant::now();
    let mut quiet = with_night(None);
    quiet.tell_time(&at("2027-03-04T01:00:00"), t0);
    assert_eq!(quiet.rules.holds.active(), [Hold::Night]);
    let mut off = with_night(Some(second("2027-03-04T07:00:00")));
    off.tell_time(&at("2027-03-04T01:00:00"), t0);
    assert_eq!(off.rules.holds.active(), []);
    off.tell_time(&at("2027-03-04T22:00:00"), t0);
    assert_eq!(off.rules.holds.active(), [Hold::Night]);
}

#[test]
fn do_not_disturb_on_and_off_inside_a_night_ends_the_night_too() {
    let t0 = Instant::now();
    let mut center = with_night(None);
    center.tell_time(&at("2027-03-03T23:00:00"), t0);
    center.set_dnd(true, None, t0);
    center.set_dnd(false, None, t0);
    assert_eq!(center.rules.holds.active(), []);
    center.tell_time(&at("2027-03-04T22:30:00"), t0);
    assert_eq!(center.rules.holds.active(), [Hold::Night]);
}

#[test]
fn a_timed_do_not_disturb_says_what_came_instead_of_that_it_is_off() {
    let t0 = Instant::now();
    let morning = Some(second("2027-03-04T08:00:00"));
    let mut center = center(false);
    center.set_dnd(true, morning, t0);
    arrive(&mut center, from("chat"), 0, None, t0);
    let out = center.tell_time(&at("2027-03-04T08:00:00"), t0);
    assert_eq!(out, [Out::Save]);
    let out = center.settle_quiet(t0 + SETTLED);
    assert_eq!(pills(&out), ["1 notification during Do Not Disturb"]);
    center.set_dnd(true, morning, t0);
    let out = center.tell_time(&at("2027-03-04T08:00:01"), t0);
    assert_eq!(pills(&out), ["Do Not Disturb Off"]);
}

#[test]
fn a_held_call_the_app_closes_was_not_missed() {
    let t0 = Instant::now();
    let mut center = center(true);
    let (id, _) = arrive(&mut center, from("inbox/chat"), 0, None, t0);
    assert_eq!(center.unseen.waiting(), 1);
    center.close_by_app(id, t0);
    assert_eq!(center.unseen.waiting(), 0);
}

#[test]
fn a_replacement_while_quiet_is_the_same_note() {
    let t0 = Instant::now();
    let mut center = center(true);
    let (id, _) = arrive(&mut center, from("chat"), 0, None, t0);
    arrive(&mut center, from("chat"), id, None, t0);
    assert_eq!(center.unseen.waiting(), 1);
    let passing = Note {
        transient: true,
        ..from("chat")
    };
    let id = center.ids.assign(0, None);
    center.ids.make_live(id);
    let out = center.notify(Note { id, ..passing }, Asking::First, Verdict::NotShown, t0);
    assert_eq!(
        out,
        [Out::Closed {
            id,
            reason: CloseReason::Dismissed
        }]
    );
    assert_eq!(
        center.unseen.waiting(),
        1,
        "one shown nowhere isn't waiting"
    );
}

#[test]
fn a_toast_that_is_up_leaves_when_quiet_words_replace_it() {
    let t0 = Instant::now();
    let mut center = center(false);
    let urgent = Note {
        timeout: None,
        ..from("chat")
    };
    let (id, _) = arrive(&mut center, urgent, 0, None, t0);
    center.follow(Screens::default(), playing(true), t0);
    assert_eq!(center.toasts().count(), 1, "from before the game");
    for no_toast in [true, false] {
        let next = Note {
            summary: "the next message".into(),
            no_toast,
            ..from("chat")
        };
        arrive(&mut center, next, id, None, t0);
        assert_eq!(center.toasts().count(), 0);
    }
    assert_eq!(center.history_newest_first[0].summary, "the next message");
    assert_eq!(center.unseen.waiting(), 1);
}

#[test]
fn a_held_note_that_comes_again_after_the_quiet_is_heard_and_was_not_missed() {
    let t0 = Instant::now();
    let mut center = center(false);
    center.follow(sharing(true), Game::default(), t0);
    let (id, _) = arrive(&mut center, from("chat"), 0, None, t0);
    center.follow(Screens::default(), Game::default(), t0);
    let (_, out) = arrive(&mut center, from("chat"), id, None, t0);
    assert_eq!(center.toasts().count(), 1);
    assert_eq!(sounds(&out), 1, "nobody heard the first one");
    assert_eq!(center.settle_quiet(t0 + SETTLED), []);
    assert_eq!(center.unseen.missed(), Value::Null);
}

#[test]
fn two_hundred_notes_never_push_out_a_timer_that_rings() {
    let t0 = Instant::now();
    let mut center = center(false);
    let ringing = Post {
        closed_to: Some("launcher.ring_closed"),
        ..vpn_post("Tea")
    };
    let timer = center.post(&ringing, 0.0);
    let id = timer.id;
    center.notify(timer, Asking::First, Verdict::NotShown, t0);
    let told: usize = (0..200)
        .map(|_| arrive(&mut center, from("chat"), 0, None, t0).1)
        .map(|out| {
            out.iter()
                .filter(|out| matches!(out, Out::ToldClosed { .. }))
                .count()
        })
        .sum();
    assert_eq!(told, 0);
    assert!(center.keeps(id));
}
