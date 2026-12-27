use serde_json::{Value, json};

use super::Reader;

const RING_SOUND: &str = "phone-incoming-call";

#[derive(Default)]
pub(super) struct Ringer {
    call: Option<String>,
    rings: bool,
}

impl Ringer {
    fn follow(&mut self, call: Option<String>) {
        self.call = call;
    }

    fn due(&self) -> Option<bool> {
        let rings = self.call.is_some();
        (rings != self.rings).then_some(rings)
    }

    fn told(&mut self, rings: bool) {
        self.rings = rings;
    }
}

pub(super) fn id(call: &Value) -> String {
    let text = |key: &str| call[key].as_str().unwrap_or_default();
    format!("{}|{}", text("service"), text("id"))
}

pub(super) fn ringing_of(call: &Value) -> Option<String> {
    let makes_no_sound = ["taking", "ending", "silent"]
        .iter()
        .any(|why| call[why] == true);
    (call["state"] == "ringing" && !makes_no_sound).then(|| id(call))
}

impl Reader {
    pub(super) fn ring_for(&mut self, ringing: Option<String>) {
        self.ringer.follow(ringing);
        let Some(rings) = self.ringer.due() else {
            return;
        };
        let ring = json!({"event": RING_SOUND, "stop": !rings});
        if self.ctx.hub.tell("sounds", "sounds.ring", ring) {
            self.ringer.told(rings);
        } else {
            log::debug!("inbox: no sounds module to ring with");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(ringer: &mut Ringer) -> Option<bool> {
        let due = ringer.due();
        if let Some(rings) = due {
            ringer.told(rings);
        }
        due
    }

    fn call(id: &str, state: &str) -> Value {
        json!({"on": true, "service": "Phone", "id": id, "state": state})
    }

    #[test]
    fn a_call_starts_the_ring_once_and_its_end_stops_it() {
        let mut ringer = Ringer::default();
        ringer.follow(ringing_of(&call("a", "ringing")));
        assert_eq!(settle(&mut ringer), Some(true));
        ringer.follow(ringing_of(&call("a", "ringing")));
        assert_eq!(settle(&mut ringer), None);
        ringer.follow(ringing_of(&call("a", "active")));
        assert_eq!(settle(&mut ringer), Some(false));
        ringer.follow(ringing_of(&json!({"on": false})));
        assert_eq!(settle(&mut ringer), None);
    }

    #[test]
    fn a_ring_nobody_took_is_due_again() {
        let mut ringer = Ringer::default();
        ringer.follow(ringing_of(&call("a", "ringing")));
        assert_eq!(ringer.due(), Some(true));
        assert_eq!(ringer.due(), Some(true));
        ringer.told(true);
        assert_eq!(ringer.due(), None);
    }

    #[test]
    fn another_call_ringing_meanwhile_keeps_the_one_ring() {
        let mut ringer = Ringer::default();
        ringer.follow(ringing_of(&call("a", "ringing")));
        assert_eq!(settle(&mut ringer), Some(true));
        ringer.follow(ringing_of(&call("b", "ringing")));
        assert_eq!(settle(&mut ringer), None);
    }

    #[test]
    fn a_call_being_answered_here_no_longer_rings() {
        let mut taking = call("a", "ringing");
        taking["taking"] = json!(true);
        assert_eq!(ringing_of(&taking), None);
        let mut ringer = Ringer::default();
        ringer.follow(ringing_of(&call("a", "ringing")));
        assert_eq!(settle(&mut ringer), Some(true));
        ringer.follow(ringing_of(&taking));
        assert_eq!(settle(&mut ringer), Some(false));
    }

    #[test]
    fn a_call_being_declined_here_no_longer_rings() {
        let mut ending = call("a", "ringing");
        ending["ending"] = json!(true);
        assert_eq!(ringing_of(&ending), None);
    }
}
