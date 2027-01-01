use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;
use std::time::Duration;
use std::time::Instant;
use std::time::SystemTime;

use serde_json::Value;
use serde_json::json;
use tokio::sync::Notify;
use tokio::sync::mpsc;
use tokio::sync::watch;

use crate::calling::can_take;
use crate::gatt::ReportKind;
use crate::pairing::CLAIM_WAIT;
use crate::pairing::Pairings;
use crate::routes::Facts;
use crate::routes::Routes;
use crate::routes::Standing;
use crate::state::Saved;

#[derive(Debug, Clone, PartialEq)]
pub struct Outgoing {
    pub device: String,
    pub kind: &'static str,
    pub body: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turn {
    Ours,
    Leaving,
    Over,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DeviceSeen {
    pub(crate) address: String,
    pub(crate) connected: bool,
    pub(crate) bonded: bool,
    pub(crate) trusted: bool,
    pub(crate) uuids: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AdapterSeen {
    pub(crate) path: String,
    pub(crate) address: String,
    pub(crate) alias: String,
    pub(crate) powered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Greeting {
    bonded: bool,
    unclaimed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Awaited {
    pub(crate) by: Instant,
    device: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Standings {
    registered: bool,
    alias: Option<String>,
    devices: BTreeMap<String, Facts>,
}

impl Standings {
    pub fn connected(&self) -> impl Iterator<Item = &str> {
        self.devices
            .iter()
            .filter(|(_, facts)| facts.connected)
            .map(|(device, _)| device.as_str())
    }
}

#[derive(Default)]
pub(crate) struct Hub {
    pub(crate) routes: Routes,
    pub(crate) sockets: HashMap<(String, ReportKind), Arc<OwnedFd>>,
    pub(crate) pairings: Pairings,
    pub(crate) saved: Saved,
    pub(crate) devices: HashMap<String, DeviceSeen>,
    pub(crate) unclaimed: HashMap<String, Awaited>,
    pub(crate) linked: BTreeSet<String>,
    pub(crate) adapter: Option<AdapterSeen>,
    pub(crate) registered: bool,
    pub(crate) greeted: BTreeMap<String, Greeting>,
    pub(crate) sounding: BTreeSet<String>,
    pub(crate) hands_free: BTreeMap<String, String>,
    pub(crate) hands_free_hushed: BTreeSet<String>,
    pub(crate) calling: BTreeMap<String, usize>,
}

impl Hub {
    pub(crate) fn address_of_path(&self, path: &str) -> Option<String> {
        self.devices.get(path).map(|device| device.address.clone())
    }

    pub(crate) fn path_of_address(&self, address: &str) -> Option<String> {
        self.devices
            .iter()
            .find(|(_, device)| device.address == address)
            .map(|(path, _)| path.clone())
    }

    pub(crate) fn device_changed(&mut self, path: &str, seen: DeviceSeen) {
        self.routes.seen(&seen.address, seen.connected, seen.bonded);
        if !seen.connected {
            self.sockets
                .retain(|(address, _), _| *address != seen.address);
        }
        self.devices.insert(path.to_owned(), seen);
    }

    pub(crate) fn device_of(&self, object: &str) -> Option<String> {
        self.devices
            .keys()
            .find(|path| {
                object
                    .strip_prefix(path.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
            .cloned()
    }

    pub(crate) fn sound_allowed(&self, path: &str) -> bool {
        self.devices
            .get(path)
            .and_then(|device| self.routes.owners().get(&device.address))
            .is_none_or(|owner| self.saved.sound.contains(owner))
    }

    pub(crate) fn ready_devices(&self) -> BTreeSet<String> {
        let powered = self.adapter.as_ref().is_some_and(|adapter| adapter.powered);
        self.routes
            .owners()
            .iter()
            .filter(|(address, _)| {
                self.path_of_address(address)
                    .and_then(|path| self.devices.get(&path))
                    .is_some_and(|seen| can_take(seen, powered))
            })
            .map(|(_, device)| device.clone())
            .collect()
    }

    pub(crate) fn calling_address(&self, address: &str) -> bool {
        self.routes
            .owners()
            .get(address)
            .is_some_and(|owner| self.calling.contains_key(owner))
    }

    pub(crate) fn calls_allowed(&self, path: &str) -> bool {
        self.devices
            .get(path)
            .and_then(|device| self.routes.owners().get(&device.address))
            .is_some_and(|owner| self.calling.contains_key(owner))
    }

    pub(crate) fn device_gone(&mut self, path: &str) -> bool {
        let prefix = format!("{path}/");
        self.sounding
            .retain(|transport| !transport.starts_with(&prefix));
        if let Some(device) = self.devices.remove(path) {
            self.routes.gone(&device.address);
            self.sockets
                .retain(|(address, _), _| *address != device.address);
        }
        self.claim_settled(path)
    }

    pub(crate) fn await_claim(&mut self, path: &str, deadline: Instant, device: Option<&str>) {
        let awaited = Awaited {
            by: deadline,
            device: device.map(str::to_owned),
        };
        self.unclaimed.insert(path.to_owned(), awaited);
        let left = deadline.saturating_duration_since(Instant::now());
        self.saved
            .unclaimed
            .insert(path.to_owned(), unix_seconds(SystemTime::now() + left));
    }

    pub(crate) fn forget_bond(&mut self, address: String) {
        if self.adapter.is_none() {
            self.saved.forgotten.insert(address);
        } else if let Some(path) = self.path_of_address(&address) {
            self.await_claim(&path, Instant::now(), None);
        }
    }

    pub(crate) fn queue_forgotten(&mut self) -> bool {
        let forgotten = std::mem::take(&mut self.saved.forgotten);
        for address in &forgotten {
            if let Some(path) = self.path_of_address(address) {
                self.await_claim(&path, Instant::now(), None);
            }
        }
        !forgotten.is_empty()
    }

    pub(crate) fn claim_settled(&mut self, path: &str) -> bool {
        self.unclaimed.remove(path);
        self.saved.unclaimed.remove(path).is_some()
    }

    pub(crate) fn greeting(&self, device: &str, now: Instant) -> Greeting {
        Greeting {
            bonded: self.routes.bonded_here(device),
            unclaimed: self.unclaimed.values().any(|awaited| {
                awaited.by > now && awaited.device.as_deref().is_none_or(|its| its == device)
            }),
        }
    }

    pub(crate) fn standing(&self, device: &str) -> Standing {
        if self.registered {
            self.routes.facts(device).standing()
        } else {
            Standing::Off
        }
    }

    fn standings(&self) -> Standings {
        Standings {
            registered: self.registered,
            alias: self.adapter.as_ref().map(|adapter| adapter.alias.clone()),
            devices: self
                .linked
                .iter()
                .chain(self.routes.owners().values())
                .map(|device| (device.clone(), self.routes.facts(device)))
                .collect(),
        }
    }

    fn restore_unclaimed(&mut self) {
        let (now, wall) = (Instant::now(), unix_seconds(SystemTime::now()));
        for (path, by) in &self.saved.unclaimed {
            let left = Duration::from_secs(by.saturating_sub(wall)).min(CLAIM_WAIT);
            let awaited = Awaited {
                by: now + left,
                device: None,
            };
            self.unclaimed.insert(path.clone(), awaited);
        }
    }

    pub(crate) fn bluez_restarted(&mut self) {
        self.routes.bluez_restarted();
        self.sockets.clear();
        self.devices.clear();
        self.adapter = None;
        self.registered = false;
        self.greeted.clear();
        self.sounding.clear();
    }
}

fn unix_seconds(at: SystemTime) -> u64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

pub(crate) struct Shared {
    hub: Mutex<Hub>,
    reach: watch::Sender<BTreeSet<String>>,
    standings: watch::Sender<Standings>,
    ready: watch::Sender<BTreeSet<String>>,
    turn: watch::Sender<Turn>,
    pub(crate) broadcasts: mpsc::Sender<(ReportKind, Vec<u8>)>,
    pub(crate) outgoing: mpsc::UnboundedSender<Outgoing>,
    pub(crate) passkeys: Notify,
    pub(crate) wake: Notify,
    pub(crate) state_path: PathBuf,
}

pub(crate) struct Channels {
    pub(crate) broadcasts: mpsc::Receiver<(ReportKind, Vec<u8>)>,
    pub(crate) outgoing: mpsc::UnboundedReceiver<Outgoing>,
}

const BROADCAST_QUEUE: usize = 64;

impl Shared {
    pub(crate) fn new(state_path: PathBuf) -> (Arc<Shared>, Channels) {
        let (broadcasts, broadcasts_rx) = mpsc::channel(BROADCAST_QUEUE);
        let (outgoing, outgoing_rx) = mpsc::unbounded_channel();
        let hub = Hub {
            saved: Saved::load(&state_path),
            ..Hub::default()
        };
        let mut routes = Routes::default();
        for (address, device) in &hub.saved.owners {
            routes.own(address, device);
        }
        let mut hub = Hub { routes, ..hub };
        hub.restore_unclaimed();
        let shared = Shared {
            hub: Mutex::new(hub),
            reach: watch::Sender::new(BTreeSet::new()),
            standings: watch::Sender::new(Standings::default()),
            ready: watch::Sender::new(BTreeSet::new()),
            turn: watch::Sender::new(Turn::Over),
            broadcasts,
            outgoing,
            passkeys: Notify::new(),
            wake: Notify::new(),
            state_path,
        };
        let channels = Channels {
            broadcasts: broadcasts_rx,
            outgoing: outgoing_rx,
        };
        (Arc::new(shared), channels)
    }

    pub(crate) fn hub(&self) -> MutexGuard<'_, Hub> {
        self.hub.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn changed(&self, hub: &Hub) {
        let reachable = hub.routes.reachable();
        self.reach.send_if_modified(|known| {
            let differs = *known != reachable;
            if differs {
                known.clone_from(&reachable);
            }
            differs
        });
        let ready = hub.ready_devices();
        self.ready.send_if_modified(|known| {
            let differs = *known != ready;
            if differs {
                known.clone_from(&ready);
            }
            differs
        });
        let standings = hub.standings();
        self.standings.send_if_modified(|known| {
            let differs = *known != standings;
            if differs {
                let all = known.registered != standings.registered;
                for (device, facts) in &standings.devices {
                    if all || known.devices.get(device) != Some(facts) {
                        log::info!(
                            "{device} over Bluetooth: {} ({facts})",
                            hub.standing(device).word()
                        );
                    }
                }
                known.clone_from(&standings);
            }
            differs
        });
        self.wake.notify_one();
    }

    pub(crate) fn save(&self, hub: &mut Hub) {
        hub.saved.owners = hub.routes.owners().clone();
        if let Err(error) = hub.saved.save(&self.state_path) {
            log::warn!("Bluetooth pairings were not saved: {error}");
        }
    }

    pub(crate) fn turn(&self) -> watch::Receiver<Turn> {
        self.turn.subscribe()
    }

    pub(crate) fn has_turn(&self) -> bool {
        *self.turn.borrow() == Turn::Ours
    }

    pub(crate) fn begin_turn(&self) {
        self.turn.send_replace(Turn::Ours);
    }

    pub(crate) fn leave_turn(&self) {
        self.turn.send_if_modified(|turn| {
            let leaves = *turn == Turn::Ours;
            if leaves {
                *turn = Turn::Leaving;
            }
            leaves
        });
    }

    pub(crate) fn turn_left(&self) {
        self.turn.send_if_modified(|turn| {
            let left = *turn == Turn::Leaving;
            if left {
                *turn = Turn::Over;
            }
            left
        });
    }

    pub(crate) fn reachable(&self) -> watch::Receiver<BTreeSet<String>> {
        self.reach.subscribe()
    }

    pub(crate) fn ready(&self) -> watch::Receiver<BTreeSet<String>> {
        self.ready.subscribe()
    }

    pub(crate) fn standings(&self) -> watch::Receiver<Standings> {
        self.standings.subscribe()
    }

    pub(crate) fn hello(&self, device: &str, ask: bool) -> Option<Value> {
        let mut hub = self.hub();
        let adapter = hub.adapter.clone()?;
        if !hub.registered {
            return None;
        }
        let known = hub.saved.tokens.contains_key(device);
        let token = hub.saved.token(device);
        if !known {
            self.save(&mut hub);
        }
        let greeting = hub.greeting(device, Instant::now());
        hub.greeted.insert(device.to_owned(), greeting);
        Some(json!({
            "address": adapter.address,
            "alias": adapter.alias,
            "token": token,
            "ask": ask,
            "bonded": greeting.bonded,
            "unclaimed": greeting.unclaimed,
        }))
    }

    pub(crate) fn send(&self, device: &str, kind: &'static str, body: Value) {
        let outgoing = Outgoing {
            device: device.to_owned(),
            kind,
            body,
        };
        if self.outgoing.send(outgoing).is_err() {
            log::debug!("{kind} for {device} dropped: nothing is sending any more");
        }
    }
}

#[cfg(test)]
pub(crate) fn test_folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mars-link-bt-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[cfg(test)]
mod tests {
    use super::test_folder as folder;
    use super::*;

    const BOND: &str = "/org/bluez/hci0/dev_AA_AA_AA_AA_AA_01";

    #[test]
    fn a_bond_waiting_for_its_claim_is_still_removed_after_a_restart() {
        let dir = folder("unclaimed");
        let path = dir.join("bluetooth.json");
        let (shared, _channels) = Shared::new(path.clone());
        {
            let mut hub = shared.hub();
            hub.await_claim(BOND, Instant::now() + CLAIM_WAIT, None);
            hub.await_claim(
                "/org/bluez/hci0/dev_AA_AA_AA_AA_AA_02",
                Instant::now(),
                None,
            );
            shared.save(&mut hub);
        }
        drop(shared);
        let (shared, _channels) = Shared::new(path.clone());
        let now = Instant::now();
        {
            let hub = shared.hub();
            assert_eq!(hub.unclaimed.len(), 2);
            let due = hub.unclaimed[BOND].by;
            assert!(due <= now + CLAIM_WAIT && due > now, "{:?}", due - now);
            assert!(hub.unclaimed["/org/bluez/hci0/dev_AA_AA_AA_AA_AA_02"].by <= now);
        }
        {
            let mut hub = shared.hub();
            assert!(hub.claim_settled(BOND));
            assert!(hub.device_gone("/org/bluez/hci0/dev_AA_AA_AA_AA_AA_02"));
            hub.bluez_restarted();
            shared.save(&mut hub);
        }
        drop(shared);
        let (shared, _channels) = Shared::new(path);
        assert!(shared.hub().unclaimed.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_bond_forgotten_without_an_adapter_is_removed_once_bluez_lists_it() {
        let dir = folder("forgotten");
        let path = dir.join("bluetooth.json");
        let address = "AA:AA:AA:AA:AA:01";
        let (shared, _channels) = Shared::new(path.clone());
        {
            let mut hub = shared.hub();
            hub.forget_bond(address.to_owned());
            assert!(hub.unclaimed.is_empty());
            shared.save(&mut hub);
        }
        drop(shared);
        let (shared, _channels) = Shared::new(path);
        {
            let mut hub = shared.hub();
            let seen = DeviceSeen {
                address: address.to_owned(),
                bonded: true,
                ..DeviceSeen::default()
            };
            hub.device_changed(BOND, seen);
            hub.adapter = Some(AdapterSeen::default());
            assert!(hub.queue_forgotten());
            assert!(hub.unclaimed[BOND].by <= Instant::now());
            assert!(!hub.queue_forgotten());
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    fn registered(shared: &Shared) {
        let mut hub = shared.hub();
        hub.adapter = Some(AdapterSeen {
            path: "/org/bluez/hci0".to_owned(),
            address: "30:00:00:00:00:01".to_owned(),
            alias: "Test Laptop".to_owned(),
            powered: true,
        });
        hub.registered = true;
        shared.changed(&hub);
    }

    #[test]
    fn a_greeting_tells_a_bond_that_still_waits_for_its_claim() {
        let dir = folder("greeting");
        let (shared, _channels) = Shared::new(dir.join("bluetooth.json"));
        assert_eq!(shared.hello("tab", false), None);
        registered(&shared);
        let hello = shared.hello("tab", false).expect("a hello");
        assert_eq!(
            (&hello["bonded"], &hello["unclaimed"]),
            (&json!(false), &json!(false))
        );
        let soon = Instant::now() + CLAIM_WAIT;
        shared.hub().await_claim(BOND, soon, Some("tab"));
        let hello = shared.hello("tab", false).expect("a hello");
        assert_eq!(
            (&hello["bonded"], &hello["unclaimed"]),
            (&json!(false), &json!(true))
        );
        let other = shared.hello("phone", false).expect("a hello");
        assert_eq!(other["unclaimed"], false);
        shared.hub().await_claim(BOND, soon, None);
        let other = shared.hello("phone", false).expect("a hello");
        assert_eq!(other["unclaimed"], true);
        shared.hub().await_claim(BOND, Instant::now(), Some("tab"));
        let hello = shared.hello("tab", false).expect("a hello");
        assert_eq!(hello["unclaimed"], false);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_device_reads_off_until_the_keyboard_is_registered_and_that_is_told() {
        let dir = folder("off");
        let (shared, _channels) = Shared::new(dir.join("bluetooth.json"));
        let mut standings = shared.standings();
        assert_eq!(shared.hub().standing("tab"), Standing::Off);
        registered(&shared);
        assert!(standings.has_changed().expect("the sender lives"));
        standings.mark_unchanged();
        assert_eq!(shared.hub().standing("tab"), Standing::Unpaired);
        let mut hub = shared.hub();
        hub.bluez_restarted();
        shared.changed(&hub);
        assert_eq!(hub.standing("tab"), Standing::Off);
        drop(hub);
        assert!(standings.has_changed().expect("the sender lives"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_restart_of_bluetoothd_keeps_the_bonds_waiting_for_a_claim() {
        let dir = folder("restart");
        let (shared, _channels) = Shared::new(dir.join("bluetooth.json"));
        let mut hub = shared.hub();
        hub.await_claim(BOND, Instant::now() + CLAIM_WAIT, None);
        hub.bluez_restarted();
        assert!(hub.unclaimed.contains_key(BOND));
        drop(hub);
        std::fs::remove_dir_all(&dir).ok();
    }
}
