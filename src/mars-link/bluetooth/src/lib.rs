mod bluez;
mod calling;
pub mod gatt;
pub mod pairing;
pub mod port;
pub mod routes;
mod shared;
pub mod state;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use serde_json::Value;
use tokio::sync::mpsc;
use tokio::sync::watch;
use zbus::Connection;

pub use crate::bluez::ADVERTISING;
pub use crate::bluez::BLUEZ;
pub use crate::bluez::adapter_with;
pub use crate::bluez::tolerate_repeats;
pub use crate::calling::Linked;
use crate::pairing::Opening;
pub use crate::port::Port;
use crate::routes::KeyboardLink;
use crate::routes::Removal;
pub use crate::routes::Standing;
use crate::routes::Told;
pub use crate::shared::Outgoing;
use crate::shared::Shared;
pub use crate::shared::Standings;
use crate::shared::Turn;

pub const HELLO: &str = "mars.bluetooth";
pub const STATE: &str = "mars.bluetooth.state";
pub const PAIR: &str = "mars.bluetooth.pair";
pub const HERE: &str = "mars.pointer.here";
pub const RECEIVED: &[&str] = &[STATE, PAIR];
pub const SENT: &[&str] = &[HELLO, HERE];
const LET_GO_LIMIT: Duration = Duration::from_secs(5);

pub struct Options {
    pub state_path: PathBuf,
    pub presence: String,
}

#[derive(Clone)]
pub struct Bluetooth {
    shared: Arc<Shared>,
    system: Option<Connection>,
}

impl Bluetooth {
    pub async fn start(
        system: Connection,
        options: Options,
    ) -> zbus::Result<(Bluetooth, mpsc::UnboundedReceiver<Outgoing>)> {
        let (shared, channels) = Shared::new(options.state_path);
        bluez::app::export(&system, &shared).await?;
        bluez::advert::export(&system, options.presence).await?;
        system
            .object_server()
            .at(
                bluez::AGENT_PATH,
                bluez::agent::Agent {
                    shared: Arc::clone(&shared),
                },
            )
            .await?;
        tokio::spawn(bluez::follow::run(
            system.clone(),
            Arc::clone(&shared),
            channels.broadcasts,
        ));
        let bluetooth = Bluetooth {
            shared,
            system: Some(system),
        };
        Ok((bluetooth, channels.outgoing))
    }

    pub fn take_up(&self) {
        self.shared.begin_turn();
    }

    pub async fn let_go(&self) {
        let mut turn = self.shared.turn();
        self.shared.leave_turn();
        let left = turn.wait_for(|turn| *turn == Turn::Over);
        if tokio::time::timeout(LET_GO_LIMIT, left).await.is_err() {
            log::warn!("BlueZ took too long to give up the Bluetooth keyboard and mouse");
        }
    }

    #[must_use]
    pub fn port(&self) -> Port {
        Port::new(Arc::clone(&self.shared))
    }

    #[must_use]
    pub fn reachable(&self) -> watch::Receiver<BTreeSet<String>> {
        self.shared.reachable()
    }

    #[must_use]
    pub fn standings(&self) -> watch::Receiver<Standings> {
        self.shared.standings()
    }

    #[must_use]
    pub fn standing(&self, device: &str) -> Standing {
        self.shared.hub().standing(device)
    }

    #[must_use]
    pub fn alias(&self) -> Option<String> {
        self.shared
            .hub()
            .adapter
            .as_ref()
            .map(|adapter| adapter.alias.clone())
    }

    #[must_use]
    pub fn sound(&self) -> BTreeSet<String> {
        self.shared.hub().saved.sound.clone()
    }

    #[must_use]
    pub fn allow_sound(&self, device: &str, on: bool) -> bool {
        let mut hub = self.shared.hub();
        if !hub.routes.owners().values().any(|owner| owner == device) {
            return false;
        }
        let changed = if on {
            hub.saved.sound.insert(device.to_owned())
        } else {
            hub.saved.sound.remove(device)
        };
        if changed {
            log::info!(
                "{device}'s sound over Bluetooth is {}",
                if on { "allowed" } else { "refused" }
            );
            self.shared.save(&mut hub);
        }
        self.shared.changed(&hub);
        true
    }

    pub fn linked(&self, devices: BTreeSet<String>) {
        let unseen: Vec<String> = {
            let mut hub = self.shared.hub();
            hub.greeted.retain(|device, _| devices.contains(device));
            let now = Instant::now();
            let unseen = devices
                .iter()
                .filter(|device| match hub.greeted.get(*device) {
                    None => true,
                    Some(greeted) => {
                        *greeted != hub.greeting(device, now)
                            && hub.saved.tokens.contains_key(*device)
                    }
                })
                .cloned()
                .collect();
            if hub.linked != devices {
                hub.linked = devices;
                self.shared.changed(&hub);
            }
            unseen
        };
        for device in unseen {
            if let Some(body) = self.shared.hello(&device, false) {
                self.shared.send(&device, HELLO, body);
            }
        }
    }

    #[must_use]
    pub fn hello(&self, device: &str, ask: bool) -> Option<Value> {
        self.shared.hello(device, ask)
    }

    #[must_use]
    pub fn on_packet(&self, device: &str, kind: &str, body: &Value) -> bool {
        match kind {
            PAIR => self.pair(device, body),
            STATE => {
                let mut hub = self.shared.hub();
                hub.routes.told(device, told(body));
                self.shared.changed(&hub);
            }
            _ => return false,
        }
        true
    }

    fn pair(&self, device: &str, body: &Value) {
        let now = Instant::now();
        let passkey = body
            .get("passkey")
            .and_then(Value::as_u64)
            .and_then(|passkey| u32::try_from(passkey).ok());
        let mut hub = self.shared.hub();
        match passkey {
            None => {
                let needed = hub.routes.needs_pairing(device);
                match hub.pairings.expect(device, needed, now) {
                    Opening::Opened => {
                        log::info!("{device} asked to pair over Bluetooth");
                        self.shared.changed(&hub);
                    }
                    Opening::AlreadyOpen => {}
                    Opening::TooSoon => {
                        log::info!("{device} asked to pair over Bluetooth again too soon");
                    }
                    Opening::NotNeeded => {
                        log::info!("{device} asked to pair over Bluetooth but is bonded already");
                    }
                }
            }
            Some(passkey) => {
                if hub.pairings.passkey_told(device, passkey, now) {
                    self.shared.passkeys.notify_waiters();
                }
            }
        }
    }

    pub fn forget(&self, device: &str) {
        let mut hub = self.shared.hub();
        hub.calling.remove(device);
        let address = hub.routes.disown(device);
        hub.saved.forget(device);
        if let Some(path) = address.and_then(|address| hub.path_of_address(&address)) {
            hub.await_claim(&path, Instant::now(), None);
        }
        self.shared.save(&mut hub);
        self.shared.changed(&hub);
    }
}

fn told(body: &Value) -> Told {
    let flag = |name: &str| body.get(name).and_then(Value::as_bool);
    let word = |name: &str| body.get(name).and_then(Value::as_str).unwrap_or_default();
    let removal = if flag("removable") == Some(true) {
        Removal::ByItsApp
    } else {
        Removal::ByHand
    };
    Told {
        bonded: flag("bonded"),
        input: flag("input") == Some(true),
        old_pairing: (flag("old") == Some(true)).then_some(removal),
        keyboard: KeyboardLink::named(word("keyboard")),
        classic: word("transport") == "classic",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TAB: &str = "AA:AA:AA:AA:AA:01";

    #[test]
    fn a_changed_bond_is_greeted_again_but_a_forgotten_device_is_not() {
        let dir = shared::test_folder("greet");
        let (shared, mut channels) = Shared::new(dir.join("bluetooth.json"));
        {
            let mut hub = shared.hub();
            hub.adapter = Some(shared::AdapterSeen::default());
            hub.registered = true;
        }
        let bluetooth = Bluetooth {
            shared,
            system: None,
        };
        let linked = BTreeSet::from(["tab".to_owned()]);
        let mut greeted = || channels.outgoing.try_recv().ok().map(|hello| hello.body);
        bluetooth.linked(linked.clone());
        assert_eq!(greeted().expect("a first hello")["bonded"], false);
        bluetooth.linked(linked.clone());
        assert_eq!(greeted(), None);
        {
            let mut hub = bluetooth.shared.hub();
            hub.routes.own(TAB, "tab");
            hub.routes.seen(TAB, true, true);
        }
        bluetooth.linked(linked.clone());
        assert_eq!(greeted().expect("a hello for the new bond")["bonded"], true);
        bluetooth.shared.hub().routes.seen(TAB, false, false);
        bluetooth.linked(linked.clone());
        assert_eq!(greeted().expect("a hello, bond lost")["bonded"], false);
        bluetooth.shared.hub().routes.seen(TAB, true, true);
        bluetooth.linked(linked.clone());
        assert_eq!(greeted().expect("a hello, bonded again")["bonded"], true);
        bluetooth.forget("tab");
        bluetooth.linked(linked);
        assert_eq!(greeted(), None);
        assert!(!bluetooth.shared.hub().saved.tokens.contains_key("tab"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_state_from_an_older_app_reads_as_before() {
        let read = told(&json!({"bonded": true, "input": true}));
        let expected = Told {
            bonded: Some(true),
            input: true,
            ..Told::default()
        };
        assert_eq!(read, expected);
        assert_eq!(told(&json!({})), Told::default());
    }

    #[test]
    fn a_state_tells_an_old_pairing_and_what_the_keyboard_connection_did() {
        let read = told(&json!({
            "bonded": true,
            "input": false,
            "old": true,
            "removable": true,
            "keyboard": "failed",
            "transport": "classic",
        }));
        let expected = Told {
            bonded: Some(true),
            input: false,
            old_pairing: Some(Removal::ByItsApp),
            keyboard: KeyboardLink::Failed,
            classic: true,
        };
        assert_eq!(read, expected);
        let by_hand = told(&json!({"bonded": true, "old": true}));
        assert_eq!(by_hand.old_pairing, Some(Removal::ByHand));
    }
}
