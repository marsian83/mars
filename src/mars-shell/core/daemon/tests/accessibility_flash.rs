#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::thread;
use std::time::Duration;

use common::{Bus, BusKind, Core, SHORT_WAIT, eventually, snap};
use mars_core_proto::client::Client;
use mars_core_proto::{Msg, Role};
use serde_json::{Value, json};

const FLASH: &str = "accessibility.flash";
const BETWEEN_FLASHES: Duration = Duration::from_millis(1150);
const NONE_WITHIN: Duration = Duration::from_millis(300);

struct Screen {
    client: Client,
}

impl Screen {
    fn watching(core: &Core) -> Screen {
        let mut client = core.client(Role::Ui);
        client.sub(&[FLASH]).unwrap().unwrap();
        Screen { client }
    }

    fn flashed(&mut self, within: Duration) -> Option<Value> {
        while let Some(message) = self.client.recv_timeout(within).unwrap() {
            if let Msg::Ev { data, .. } = message {
                return Some(data["colour"].clone());
            }
        }
        None
    }
}

fn core(bus: &Bus) -> Core {
    let core = Core::start_with(
        &["--modules", "accessibility,notify,sounds"],
        &[("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str())],
    );
    eventually(SHORT_WAIT, || {
        snap(&core.socket(), "notify")["server"] == "owned"
    });
    core
}

fn asked(page: &mut Client, verb: &str, args: Value) {
    page.call(verb, args).unwrap().unwrap();
}

#[test]
fn a_notification_flashes_only_while_it_is_on_and_in_the_chosen_colour() {
    let bus = Bus::start(BusKind::Session);
    let core = core(&bus);
    let mut page = core.client(Role::Ctl);
    let mut screen = Screen::watching(&core);
    let posted = json!({"app": "Chat", "summary": "Hello"});
    asked(&mut page, "notify.post", posted.clone());
    assert_eq!(screen.flashed(NONE_WITHIN), None);

    asked(&mut page, "accessibility.set", json!({"flash": true}));
    assert_eq!(screen.flashed(NONE_WITHIN), None, "nothing arrived");
    asked(&mut page, "notify.post", posted.clone());
    assert_eq!(screen.flashed(SHORT_WAIT), Some(json!("yellow")));
    asked(&mut page, "notify.post", posted);
    assert_eq!(screen.flashed(NONE_WITHIN), None, "one at a time");

    thread::sleep(BETWEEN_FLASHES);
    let green = json!({"flash_colour": "green"});
    asked(&mut page, "accessibility.set", green);
    assert_eq!(screen.flashed(SHORT_WAIT), Some(json!("green")));
    let state = snap(&core.socket(), "accessibility");
    assert_eq!(state["flash_colour"], "green");
    thread::sleep(BETWEEN_FLASHES);
    let its_own_answer = json!({"app": "Shot", "summary": "Saved", "flashes": false});
    asked(&mut page, "notify.post", its_own_answer);
    assert_eq!(screen.flashed(NONE_WITHIN), None);
    let refused = page
        .call("accessibility.set", json!({"flash_colour": "red"}))
        .unwrap()
        .unwrap_err();
    assert_eq!(refused.code, "bad_request");
    let refused = page.call(FLASH, json!({})).unwrap().unwrap_err();
    assert_eq!(refused.code, "unknown", "only Mars's own modules flash");
}

#[test]
fn picking_a_colour_shows_it_also_the_same_one_and_while_it_is_off() {
    let bus = Bus::start(BusKind::Session);
    let core = core(&bus);
    let mut page = core.client(Role::Ctl);
    let mut screen = Screen::watching(&core);
    for _ in 0..2 {
        asked(
            &mut page,
            "accessibility.set",
            json!({"flash_colour": "pink"}),
        );
        assert_eq!(screen.flashed(SHORT_WAIT), Some(json!("pink")));
        thread::sleep(BETWEEN_FLASHES);
    }
}

#[test]
fn a_ring_flashes_when_it_starts_and_goes_on_until_it_stops() {
    let bus = Bus::start(BusKind::Session);
    let core = core(&bus);
    let mut page = core.client(Role::Ctl);
    asked(&mut page, "accessibility.set", json!({"flash": true}));
    let mut screen = Screen::watching(&core);
    let call = "phone-incoming-call";
    asked(&mut page, "sounds.ring", json!({"event": call}));
    assert!(screen.flashed(SHORT_WAIT).is_some());
    asked(&mut page, "sounds.ring", json!({"event": call}));
    assert_eq!(screen.flashed(Duration::from_secs(2)), None);
    assert!(screen.flashed(SHORT_WAIT).is_some());
    asked(
        &mut page,
        "sounds.ring",
        json!({"event": call, "stop": true}),
    );
    assert_eq!(screen.flashed(Duration::from_secs(4)), None);
    asked(&mut page, "sounds.ring", json!({"event": "no such event"}));
    assert_eq!(screen.flashed(NONE_WITHIN), None);
}
