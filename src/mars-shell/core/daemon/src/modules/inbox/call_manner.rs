use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::look;
use super::ringing;

pub(super) const PHONE_CALLS: &str = "inbox/phone";
const PHONE: &str = "Phone";
const SAID_TO_ANYONE: [&str; 28] = [
    "on",
    "id",
    "state",
    "service",
    "phone",
    "video",
    "group",
    "since",
    "alerting",
    "answer",
    "decline",
    "hang_up",
    "close",
    "taking",
    "ending",
    "here",
    "bring_here",
    "to_phone",
    "keypad",
    "muted",
    "silent",
    "camera",
    "camera_note",
    "video_out",
    "turned",
    "hand",
    "sharing",
    "quiet",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CallManner {
    shows: bool,
    rings: bool,
    without_its_words: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Told {
    pub(super) card: Value,
    pub(super) rings_for: Option<String>,
}

#[derive(Default)]
pub(super) struct HeldBack(BTreeSet<String>);

fn flag(call: &Value, name: &str) -> bool {
    call[name] == true
}

fn is_from_a_phone(call: &Value) -> bool {
    flag(call, "phone")
}

fn service(call: &Value) -> &str {
    call["service"].as_str().unwrap_or_default()
}

fn key(call: &Value) -> String {
    if is_from_a_phone(call) {
        PHONE_CALLS.into()
    } else {
        format!("inbox/{}", look::app_name(service(call)).to_lowercase())
    }
}

fn taken_here(call: &Value) -> bool {
    if is_from_a_phone(call) {
        flag(call, "here") || flag(call, "taking")
    } else {
        call["state"] == "connecting" || call["state"] == "active"
    }
}

impl CallManner {
    fn told_by(notify: Option<&Value>, call: &Value) -> CallManner {
        let calls = notify.map(|notify| &notify["calls"]);
        let told = |name: &str, usual: bool| {
            calls
                .and_then(|calls| {
                    let own = &calls["apps"][key(call)];
                    own[name].as_bool().or(calls["others"][name].as_bool())
                })
                .unwrap_or(usual)
        };
        let only_its_own_people_see_it = flag(call, "sharing")
            && calls.is_some_and(|calls| calls["only_one_app_shares"] == true);
        CallManner {
            shows: told("shows", true),
            rings: told("rings", true),
            without_its_words: !only_its_own_people_see_it
                && told("without_its_words", notify.is_some()),
        }
    }

    fn shaped(self, call: Value) -> Value {
        match call {
            Value::Object(fields) if self.without_its_words => {
                Value::Object(without_its_words(fields))
            }
            whole => whole,
        }
    }
}

impl HeldBack {
    pub(super) fn told(&mut self, notify: Option<&Value>, calls: Vec<Value>) -> Told {
        let mut rings_for = None;
        let mut shown = None;
        let mut held = None;
        let mut still_held = BTreeSet::new();
        for call in calls {
            let manner = CallManner::told_by(notify, &call);
            let id = ringing::id(&call);
            if manner.rings && rings_for.is_none() {
                rings_for = ringing::ringing_of(&call);
            }
            if self.holds(manner, &call, &id) {
                still_held.insert(id);
                held.get_or_insert((manner, call));
            } else {
                shown.get_or_insert((manner, call));
            }
        }
        self.0 = still_held;
        let card = match (shown, held) {
            (Some((manner, call)), _) => manner.shaped(call),
            (None, Some((manner, mut call))) => {
                call["quiet"] = json!(true);
                manner.shaped(call)
            }
            (None, None) => json!({"on": false}),
        };
        Told { card, rings_for }
    }

    fn holds(&self, manner: CallManner, call: &Value, id: &str) -> bool {
        if call["state"] == "ringing" {
            !manner.shows
        } else {
            self.0.contains(id) && !taken_here(call)
        }
    }
}

fn without_its_words(mut fields: Map<String, Value>) -> Map<String, Value> {
    fields.retain(|name, _| SAID_TO_ANYONE.contains(&name.as_str()));
    let app = if fields.get("phone") == Some(&json!(true)) {
        PHONE.to_string()
    } else {
        let service = fields.get("service").and_then(Value::as_str);
        look::app_name(service.unwrap_or_default())
    };
    fields.insert("name".into(), app.into());
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notify(others: &Value, apps: &Value) -> Value {
        json!({"calls": {"others": others, "apps": apps}})
    }

    fn quiet() -> Value {
        json!({"shows": false, "rings": false, "without_its_words": false})
    }

    fn may() -> Value {
        json!({"shows": true, "rings": true, "without_its_words": false})
    }

    fn ringing(phone: bool) -> Value {
        json!({"on": true, "id": "a", "state": "ringing", "service": "WhatsApp", "phone": phone,
               "name": "Bob", "picture": "/bob.png", "line": "555 0100", "people": [["1", "Bob"]],
               "service_name": "Alice's phone", "status": "Bob is on hold", "answer": true})
    }

    fn told(notify: Option<&Value>, call: Value) -> Told {
        HeldBack::default().told(notify, vec![call])
    }

    #[test]
    fn without_a_notify_module_a_call_shows_and_rings() {
        let told = told(None, ringing(false));
        assert!(told.rings_for.is_some());
        assert_eq!(told.card, ringing(false));
    }

    #[test]
    fn until_notify_has_said_who_sees_the_screen_a_call_rings_without_a_name() {
        let told = told(Some(&json!({})), ringing(true));
        assert!(told.rings_for.is_some());
        assert_eq!(told.card["name"], PHONE);
    }

    #[test]
    fn a_call_in_a_quiet_time_neither_shows_nor_rings_unless_its_app_may() {
        let notify = notify(&quiet(), &json!({"inbox/whatsapp": may()}));
        let phone = told(Some(&notify), ringing(true));
        assert_eq!(phone.rings_for, None);
        assert_eq!(phone.card["quiet"], true);
        let chat = told(Some(&notify), ringing(false));
        assert!(chat.rings_for.is_some());
        assert_eq!(chat.card, ringing(false));
    }

    #[test]
    fn a_second_account_follows_its_app() {
        let notify = notify(&may(), &json!({"inbox/whatsapp": quiet()}));
        let mut call = ringing(false);
        call["service"] = json!("WhatsApp2");
        assert_eq!(told(Some(&notify), call).rings_for, None);
    }

    #[test]
    fn on_a_shared_screen_a_call_says_only_which_app_from_its_ring_to_its_end() {
        let bare = json!({"shows": true, "rings": true, "without_its_words": true});
        let notify = notify(&bare, &json!({}));
        for phone in [true, false] {
            for state in ["ringing", "calling", "connecting", "active", "ended"] {
                let mut call = ringing(phone);
                call["state"] = json!(state);
                let shown = told(Some(&notify), call).card;
                assert_eq!(shown["name"], if phone { "Phone" } else { "WhatsApp" });
                assert_eq!(shown["answer"], true, "its buttons stay");
                for word in ["Bob", "bob", "555", "Alice"] {
                    assert!(!shown.to_string().contains(word), "{word} in {shown}");
                }
            }
        }
    }

    #[test]
    fn a_call_that_alone_shares_the_screen_keeps_its_faces() {
        let bare = json!({"shows": true, "rings": true, "without_its_words": true});
        let mut call = ringing(false);
        call["state"] = json!("active");
        call["sharing"] = json!(true);
        let mut notify = notify(&bare, &json!({}));
        let also_recorded = told(Some(&notify), call.clone()).card;
        assert_eq!(also_recorded["name"], "WhatsApp");
        notify["calls"]["only_one_app_shares"] = json!(true);
        assert_eq!(told(Some(&notify), call.clone()).card, call);
    }

    #[test]
    fn a_held_chat_call_shows_once_it_is_answered_here_and_not_when_it_ends_unanswered() {
        let notify = notify(&quiet(), &json!({}));
        for (state, stays_quiet) in [("connecting", false), ("active", false), ("ended", true)] {
            let mut held = HeldBack::default();
            held.told(Some(&notify), vec![ringing(false)]);
            let mut call = ringing(false);
            call["state"] = json!(state);
            let card = held.told(Some(&notify), vec![call]).card;
            assert_eq!(card["quiet"] == true, stays_quiet, "{state}");
        }
    }

    #[test]
    fn a_call_you_placed_shows_in_a_quiet_time() {
        let mut call = ringing(true);
        call["state"] = json!("calling");
        let shown = told(Some(&notify(&quiet(), &json!({}))), call.clone()).card;
        assert_eq!(shown, call);
    }
}
