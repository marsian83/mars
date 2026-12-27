#![expect(
    clippy::unwrap_used,
    reason = "a test stops at the first value it didn't expect, at the line that met it"
)]

pub mod common;

use std::time::Duration;

use common::Bus;
use common::BusKind;
use common::Core;
use common::eventually;
use common::screens::Screens;
use common::snap;
use mars_core_proto::Role;
use mars_core_proto::client::Client;
use serde_json::json;

const SOON: Duration = Duration::from_secs(5);
const DELL: &str = "Dell Inc. DELL U2723QE 7XQ1234";

fn toasted(core: &Core) -> usize {
    snap(&core.socket(), "notify.toasts")
        .as_array()
        .unwrap()
        .len()
}

fn post(ctl: &mut Client, summary: &str) {
    ctl.call(
        "notify.post",
        json!({"app": "Test", "summary": summary, "urgency": 1}),
    )
    .unwrap()
    .unwrap();
}

fn mirroring(core: &Core) -> bool {
    snap(&core.socket(), "arrangement")["mirroring"] == true
}

#[test]
fn notes_wait_quietly_while_a_screen_mirrors_when_chosen() {
    let screens = Screens::new("quiet", "desk.json");
    let bus = Bus::start(BusKind::Session);
    let state = screens.root.join("state");
    let core = screens.core(
        "arrangement,notify",
        &[],
        &[
            ("DBUS_SESSION_BUS_ADDRESS", bus.address.as_str()),
            ("XDG_STATE_HOME", state.to_str().unwrap()),
        ],
    );
    eventually(SOON, || snap(&core.socket(), "notify")["server"] == "owned");
    eventually(SOON, || {
        snap(&core.socket(), "arrangement")["things"]
            .as_array()
            .is_some_and(|things| things.len() == 2)
    });
    let mut ui = core.client(Role::Ui);
    let mut ctl = core.client(Role::Ctl);

    ui.call("arrangement.use", json!({"id": DELL, "use": "mirror"}))
        .unwrap()
        .unwrap();
    eventually(SOON, || mirroring(&core));
    post(&mut ctl, "while mirroring");
    eventually(SOON, || {
        snap(&core.socket(), "notify.list")
            .as_array()
            .unwrap()
            .len()
            == 1
    });
    assert_eq!(toasted(&core), 0, "held, not toasted");
    assert_eq!(snap(&core.socket(), "notify")["dnd"], false);

    ui.call(
        "arrangement.choose",
        json!({"quiet_while_mirroring": false}),
    )
    .unwrap()
    .unwrap();
    post(&mut ctl, "the choice is off");
    eventually(SOON, || toasted(&core) == 1);

    ui.call("arrangement.choose", json!({"quiet_while_mirroring": true}))
        .unwrap()
        .unwrap();
    eventually(SOON, || toasted(&core) == 0);
    ui.call("arrangement.revert", json!({})).unwrap().unwrap();
    eventually(SOON, || !mirroring(&core));
    post(&mut ctl, "back to one picture each");
    eventually(SOON, || toasted(&core) == 1);
}
