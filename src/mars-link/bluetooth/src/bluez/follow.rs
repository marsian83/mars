use std::collections::BTreeSet;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use futures_lite::StreamExt;
use tokio::sync::Notify;
use tokio::sync::mpsc;
use zbus::Connection;
use zbus::MatchRule;
use zbus::Message;
use zbus::MessageStream;
use zbus::message::Type;
use zbus::zvariant::ObjectPath;
use zbus::zvariant::OwnedObjectPath;

use crate::bluez::ADAPTER;
use crate::bluez::AGENT_MANAGER;
use crate::bluez::AGENT_PATH;
use crate::bluez::BLUEZ;
use crate::bluez::CALL_PROFILES;
use crate::bluez::ClassicDrop;
use crate::bluez::DEVICE;
use crate::bluez::MEDIA_PROFILES;
use crate::bluez::Properties;
use crate::bluez::TRANSPORT;
use crate::bluez::adapter_of;
use crate::bluez::advert;
use crate::bluez::advert::Calling;
use crate::bluez::app;
use crate::bluez::app::CharacteristicObject;
use crate::bluez::device_seen;
use crate::bluez::devices_of;
use crate::bluez::drop_classic;
use crate::bluez::flag;
use crate::bluez::objects;
use crate::bluez::telephony;
use crate::bluez::tolerate_repeats;
use crate::bluez::transports_of;
use crate::gatt::ReportKind;
use crate::shared::AdapterSeen;
use crate::shared::Hub;
use crate::shared::Shared;
use crate::shared::Turn;

const CHECK_EVERY: Duration = Duration::from_secs(1);
const REGISTER_AGAIN_AFTER: Duration = Duration::from_secs(30);
const AGENT_CAPABILITY: &str = "DisplayYesNo";
const TRY_AGAIN_AFTER: Duration = Duration::from_secs(5);
const TRUST: &str = "trust ";
const HUSH: &str = "hush ";
const REJECT: &str = "reject ";
const HUSH_LIMIT: Duration = Duration::from_secs(3);
const CLASSIC_DROP_LIMIT: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
struct Doing {
    calling: Calling,
    agent: bool,
    tried_register: Option<Instant>,
    guarding: Attempts,
    removing: Attempts,
}

#[derive(Debug, Default)]
struct Attempts(HashMap<String, Instant>);

impl Attempts {
    fn fresh(&mut self, wanted: Vec<String>, now: Instant) -> Vec<String> {
        self.0.retain(|what, at| {
            wanted.contains(what) && now.saturating_duration_since(*at) < TRY_AGAIN_AFTER
        });
        wanted
            .into_iter()
            .filter(|what| {
                let fresh = !self.0.contains_key(what);
                if fresh {
                    self.0.insert(what.clone(), now);
                }
                fresh
            })
            .collect()
    }
}

pub(crate) async fn run(
    system: Connection,
    shared: Arc<Shared>,
    broadcasts: mpsc::Receiver<(ReportKind, Vec<u8>)>,
) {
    tokio::spawn(broadcast(system.clone(), broadcasts));
    tokio::spawn(telephony::watch(Arc::clone(&shared)));
    let streams = match Streams::open(&system).await {
        Ok(streams) => streams,
        Err(error) => {
            log::error!("can't follow BlueZ, so no Bluetooth pointer: {error}");
            return;
        }
    };
    let restarted = Arc::new(Notify::new());
    tokio::spawn(listen(streams, Arc::clone(&shared), Arc::clone(&restarted)));
    keep_in_step(&system, &shared, &restarted).await;
}

async fn listen(streams: Streams, shared: Arc<Shared>, restarted: Arc<Notify>) {
    let Streams {
        mut owners,
        mut changes,
        mut adapter_changes,
        mut added,
        mut removed,
    } = streams;
    loop {
        tokio::select! {
            Some(_) = owners.next() => start_over(&shared, &restarted, "bluetoothd changed hands"),
            Some(Ok(message)) = changes.next() => device_changed(&shared, &message),
            Some(Ok(message)) = adapter_changes.next() => adapter_changed(&shared, &message),
            Some(Ok(message)) = added.next() => device_added(&shared, &message),
            Some(Ok(message)) = removed.next() => {
                if adapter_went(&shared, &message) {
                    start_over(&shared, &restarted, "the Bluetooth adapter went away");
                } else {
                    device_removed(&shared, &message);
                }
            }
            else => return,
        }
    }
}

fn start_over(shared: &Shared, restarted: &Notify, why: &str) {
    log::info!("{why}; the Bluetooth pointer starts over");
    let mut hub = shared.hub();
    hub.bluez_restarted();
    shared.changed(&hub);
    restarted.notify_one();
}

async fn keep_in_step(system: &Connection, shared: &Shared, restarted: &Notify) {
    let mut doing = Doing::default();
    let mut turn = shared.turn();
    turn.mark_changed();
    let mut tick = tokio::time::interval(CHECK_EVERY);
    loop {
        tokio::select! {
            () = restarted.notified() => {
                doing = Doing::default();
                sync(system, shared, &mut doing).await;
            }
            Ok(()) = turn.changed() => {
                let now = *turn.borrow_and_update();
                match now {
                    Turn::Ours => {
                        doing = Doing::default();
                        sync(system, shared, &mut doing).await;
                    }
                    Turn::Leaving => {
                        give_up(system, shared, &doing).await;
                        doing = Doing::default();
                        shared.turn_left();
                    }
                    Turn::Over => {}
                }
            }
            () = shared.wake.notified() => reconcile(system, shared, &mut doing).await,
            _ = tick.tick() => {
                if !shared.hub().registered {
                    sync(system, shared, &mut doing).await;
                }
                reconcile(system, shared, &mut doing).await;
            }
        }
    }
}

struct Streams {
    owners: MessageStream,
    changes: MessageStream,
    adapter_changes: MessageStream,
    added: MessageStream,
    removed: MessageStream,
}

impl Streams {
    async fn open(system: &Connection) -> zbus::Result<Streams> {
        let owners = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")?
            .interface("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .arg(0, BLUEZ)?
            .build();
        let changes = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BLUEZ)?
            .interface("org.freedesktop.DBus.Properties")?
            .member("PropertiesChanged")?
            .arg(0, DEVICE)?
            .build();
        let adapter_changes = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BLUEZ)?
            .interface("org.freedesktop.DBus.Properties")?
            .member("PropertiesChanged")?
            .arg(0, ADAPTER)?
            .build();
        let added = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BLUEZ)?
            .interface("org.freedesktop.DBus.ObjectManager")?
            .member("InterfacesAdded")?
            .build();
        let removed = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BLUEZ)?
            .interface("org.freedesktop.DBus.ObjectManager")?
            .member("InterfacesRemoved")?
            .build();
        Ok(Streams {
            owners: MessageStream::for_match_rule(owners, system, None).await?,
            changes: MessageStream::for_match_rule(changes, system, None).await?,
            adapter_changes: MessageStream::for_match_rule(adapter_changes, system, None).await?,
            added: MessageStream::for_match_rule(added, system, None).await?,
            removed: MessageStream::for_match_rule(removed, system, None).await?,
        })
    }
}

fn device_changed(shared: &Shared, message: &Message) {
    let Some(path) = message.header().path().map(ToString::to_string) else {
        return;
    };
    let Ok((_, properties, _)) = message
        .body()
        .deserialize::<(String, Properties, Vec<String>)>()
    else {
        return;
    };
    let mut hub = shared.hub();
    let known = hub.devices.get(&path).cloned();
    let seen = device_seen(&properties, known.as_ref());
    if seen.address.is_empty() || known.as_ref() == Some(&seen) {
        return;
    }
    hub.device_changed(&path, seen);
    shared.changed(&hub);
}

fn adapter_changed(shared: &Shared, message: &Message) {
    let Some(path) = message.header().path().map(ToString::to_string) else {
        return;
    };
    let Ok((_, properties, _)) = message
        .body()
        .deserialize::<(String, Properties, Vec<String>)>()
    else {
        return;
    };
    let Some(powered) = flag(&properties, "Powered") else {
        return;
    };
    let mut hub = shared.hub();
    if let Some(adapter) = hub.adapter.as_mut()
        && adapter.path == path
        && adapter.powered != powered
    {
        adapter.powered = powered;
        shared.changed(&hub);
    }
}

fn device_added(shared: &Shared, message: &Message) {
    let Ok((path, interfaces)) = message
        .body()
        .deserialize::<(OwnedObjectPath, HashMap<String, Properties>)>()
    else {
        return;
    };
    if interfaces.contains_key(TRANSPORT) {
        let mut hub = shared.hub();
        hub.sounding.insert(path.to_string());
        shared.changed(&hub);
        return;
    }
    let Some(properties) = interfaces.get(DEVICE) else {
        return;
    };
    let seen = device_seen(properties, None);
    let mut hub = shared.hub();
    hub.device_changed(path.as_str(), seen);
    shared.changed(&hub);
}

fn adapter_went(shared: &Shared, message: &Message) -> bool {
    let Ok((path, interfaces)) = message
        .body()
        .deserialize::<(OwnedObjectPath, Vec<String>)>()
    else {
        return false;
    };
    interfaces.iter().any(|name| name == ADAPTER)
        && shared
            .hub()
            .adapter
            .as_ref()
            .is_some_and(|adapter| adapter.path == path.as_str())
}

fn device_removed(shared: &Shared, message: &Message) {
    let Ok((path, interfaces)) = message
        .body()
        .deserialize::<(OwnedObjectPath, Vec<String>)>()
    else {
        return;
    };
    if interfaces.iter().any(|name| name == TRANSPORT) {
        shared.hub().sounding.remove(path.as_str());
        return;
    }
    if !interfaces.iter().any(|name| name == DEVICE) {
        return;
    }
    let mut hub = shared.hub();
    if hub.device_gone(path.as_str()) {
        shared.save(&mut hub);
    }
    shared.changed(&hub);
}

async fn bluez_running(system: &Connection) -> bool {
    let Ok(dbus) = zbus::fdo::DBusProxy::new(system).await else {
        return false;
    };
    let Ok(name) = zbus::names::BusName::try_from(BLUEZ) else {
        return false;
    };
    dbus.name_has_owner(name).await.unwrap_or(false)
}

async fn give_up(system: &Connection, shared: &Shared, doing: &Doing) {
    let adapter = shared
        .hub()
        .adapter
        .as_ref()
        .map(|adapter| adapter.path.clone());
    if let Some(adapter) = adapter
        && bluez_running(system).await
    {
        if doing.agent
            && let Err(error) = agent(system, false).await
        {
            log::warn!("the Bluetooth pairing agent stays on: {error}");
        }
        if doing.calling != Calling::Off
            && let Err(error) = advert::call(system, &adapter, Calling::Off).await
        {
            log::warn!("Bluetooth advertising stays on: {error}");
        }
        if doing.tried_register.is_some() {
            match app::unregister(system, &adapter).await {
                Ok(()) => log::info!("the Bluetooth keyboard and mouse are given up"),
                Err(error) => {
                    log::error!("BlueZ kept the Bluetooth keyboard and mouse: {error}");
                }
            }
        }
    }
    let mut hub = shared.hub();
    hub.bluez_restarted();
    shared.changed(&hub);
}

async fn sync(system: &Connection, shared: &Shared, doing: &mut Doing) {
    if !shared.has_turn() {
        return;
    }
    if doing
        .tried_register
        .is_some_and(|at| at.elapsed() < REGISTER_AGAIN_AFTER)
        || !bluez_running(system).await
    {
        return;
    }
    let objects = match objects(system).await {
        Ok(objects) => objects,
        Err(error) => {
            log::debug!("BlueZ isn't answering: {error}");
            return;
        }
    };
    let Some(adapter) = adapter_of(&objects) else {
        log::debug!("no Bluetooth adapter with GATT");
        return;
    };
    {
        let mut hub = shared.hub();
        for (path, seen) in devices_of(&objects) {
            hub.device_changed(&path, seen);
        }
        hub.sounding = transports_of(&objects).into_iter().collect();
        hub.adapter = Some(adapter.clone());
        if hub.queue_forgotten() {
            shared.save(&mut hub);
        }
        shared.changed(&hub);
    }
    doing.tried_register = Some(Instant::now());
    match app::register(system, &adapter.path).await {
        Ok(()) => {
            log::info!("the Bluetooth keyboard and mouse are registered with BlueZ");
            let mut hub = shared.hub();
            hub.registered = true;
            shared.changed(&hub);
        }
        Err(error) => log::error!("BlueZ refused the Bluetooth keyboard and mouse: {error}"),
    }
}

struct Plan {
    adapter: String,
    calling: Calling,
    agent: bool,
    remove: Vec<String>,
    trust: Vec<(String, bool)>,
    hush: BTreeSet<String>,
    reject: Vec<(String, String)>,
}

fn plan(shared: &Shared) -> Option<Plan> {
    let now = Instant::now();
    let mut hub = shared.hub();
    hub.pairings.close_if_over(now);
    let AdapterSeen {
        path: adapter,
        powered,
        ..
    } = hub.adapter.clone()?;
    let agent = hub.pairings.is_open(now);
    let calling = if !hub.registered {
        Calling::Off
    } else if agent {
        Calling::Pairing
    } else if hub.routes.waiting_for_link(&hub.linked) {
        Calling::Returning
    } else {
        Calling::Off
    };
    let due = hub
        .unclaimed
        .iter()
        .filter(|(_, awaited)| awaited.by <= now)
        .map(|(path, _)| path.clone());
    let remove = if powered { due.collect() } else { Vec::new() };
    let trust = hub
        .devices
        .iter()
        .filter(|(_, device)| device.bonded && hub.routes.owners().contains_key(&device.address))
        .map(|(path, device)| (path, device.trusted, hub.sound_allowed(path)))
        .filter(|(_, trusted, allowed)| trusted != allowed)
        .map(|(path, _, allowed)| (path.clone(), allowed))
        .collect();
    let (hush, reject) = gate(&hub);
    Some(Plan {
        adapter,
        calling,
        agent,
        remove,
        trust,
        hush,
        reject,
    })
}

fn gate(hub: &Hub) -> (BTreeSet<String>, Vec<(String, String)>) {
    let fresh: BTreeSet<String> = hub
        .hands_free
        .keys()
        .filter(|address| !hub.hands_free_hushed.contains(*address))
        .cloned()
        .collect();
    let hush = telephony::refused(
        &hub.devices,
        &hub.sounding,
        &fresh,
        |path| !hub.sound_allowed(path) && !hub.calls_allowed(path),
        |object| hub.device_of(object),
    );
    let reject = hush
        .iter()
        .filter_map(|path| hub.address_of_path(path))
        .map(|address| address.to_ascii_uppercase())
        .filter(|address| fresh.contains(address))
        .filter_map(|address| {
            let gateway = hub.hands_free.get(&address).cloned()?;
            Some((address, gateway))
        })
        .collect();
    (hush, reject)
}

async fn reconcile(system: &Connection, shared: &Shared, doing: &mut Doing) {
    let Some(plan) = plan(shared) else {
        return;
    };
    if plan.agent != doing.agent {
        match agent(system, plan.agent).await {
            Ok(()) => {
                log::info!(
                    "the Bluetooth pairing agent is {}",
                    if plan.agent { "on" } else { "off" }
                );
                doing.agent = plan.agent;
            }
            Err(error) => log::warn!("the Bluetooth pairing agent (on {}): {error}", plan.agent),
        }
    }
    if plan.calling != doing.calling {
        match advert::call(system, &plan.adapter, plan.calling).await {
            Ok(()) => doing.calling = plan.calling,
            Err(error) => log::warn!("Bluetooth advertising ({:?}): {error}", plan.calling),
        }
    }
    guard_sound(system, shared, &plan, doing).await;
    for path in doing.removing.fresh(plan.remove, Instant::now()) {
        log::info!("removing a Bluetooth bond that was never claimed or was forgotten");
        let device = ObjectPath::try_from(path.as_str()).map(OwnedObjectPath::from);
        let Ok(device) = device else {
            continue;
        };
        let removed = system
            .call_method(
                Some(BLUEZ),
                plan.adapter.as_str(),
                Some(ADAPTER),
                "RemoveDevice",
                &(device,),
            )
            .await;
        match tolerate_repeats(removed) {
            Ok(()) => {
                let mut hub = shared.hub();
                if hub.claim_settled(&path) {
                    shared.save(&mut hub);
                }
            }
            Err(error) => log::warn!("the bond was not removed: {error}"),
        }
    }
}

async fn guard_sound(system: &Connection, shared: &Shared, plan: &Plan, doing: &mut Doing) {
    let wanted = plan
        .reject
        .iter()
        .map(|(address, gateway)| format!("{REJECT}{address} {gateway}"))
        .chain(
            plan.trust
                .iter()
                .map(|(path, trusted)| format!("{TRUST}{trusted} {path}")),
        )
        .chain(plan.hush.iter().map(|path| format!("{HUSH}{path}")))
        .collect();
    for what in doing.guarding.fresh(wanted, Instant::now()) {
        if let Some((address, gateway)) = what
            .strip_prefix(REJECT)
            .and_then(|rest| rest.split_once(' '))
        {
            if shared.hub().calling_address(address) {
                continue;
            }
            if telephony::reject_sound(gateway).await {
                if shared.hub().calling_address(address) {
                    telephony::allow_sound(gateway).await;
                } else {
                    shared.hub().hands_free_hushed.insert(address.to_owned());
                }
            }
        } else if let Some(path) = what.strip_prefix(HUSH) {
            if shared.hub().calls_allowed(path) {
                continue;
            }
            hush(system, shared, path).await;
        } else if let Some((trusted, path)) = what
            .strip_prefix(TRUST)
            .and_then(|rest| rest.split_once(' '))
        {
            set_trusted(system, path, trusted == "true").await;
        }
    }
}

async fn set_trusted(system: &Connection, path: &str, trusted: bool) {
    let set = system
        .call_method(
            Some(BLUEZ),
            path,
            Some("org.freedesktop.DBus.Properties"),
            "Set",
            &(DEVICE, "Trusted", zbus::zvariant::Value::from(trusted)),
        )
        .await;
    match set {
        Ok(_) => log::info!(
            "a paired device's sound {} play here over Bluetooth",
            if trusted { "may" } else { "may not" }
        ),
        Err(error) => log::warn!("Bluetooth trust (to {trusted}) was not set: {error}"),
    }
}

async fn hush(system: &Connection, shared: &Shared, path: &str) {
    log::info!("a paired device started its sound here over Bluetooth; dropping that");
    match tokio::time::timeout(CLASSIC_DROP_LIMIT, drop_classic(system, path)).await {
        Ok(Ok(ClassicDrop::Dropped)) => {}
        Ok(Ok(ClassicDrop::ProfilesOnly)) => {
            let all: Vec<&str> = MEDIA_PROFILES
                .iter()
                .chain(CALL_PROFILES)
                .copied()
                .collect();
            disconnect_profiles(system, shared, path, &all).await;
        }
        Ok(Err(error)) => log::warn!("a paired device's classic link was not dropped: {error}"),
        Err(_) => log::warn!("dropping a paired device's classic link took too long"),
    }
}

async fn disconnect_profiles(system: &Connection, shared: &Shared, path: &str, profiles: &[&str]) {
    for profile in profiles {
        if CALL_PROFILES.contains(profile) && shared.hub().calls_allowed(path) {
            log::debug!("{profile} is kept: the call is being taken here");
            continue;
        }
        let body = (*profile,);
        let call = system.call_method(Some(BLUEZ), path, Some(DEVICE), "DisconnectProfile", &body);
        match tokio::time::timeout(HUSH_LIMIT, call).await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => log::debug!("disconnecting {profile}: {error}"),
            Err(_) => log::debug!("disconnecting {profile} took too long"),
        }
    }
}

async fn agent(system: &Connection, wanted: bool) -> zbus::Result<()> {
    let path = ObjectPath::from_static_str_unchecked(AGENT_PATH);
    let call = |method: &'static str, with_capability: bool| {
        let path = path.clone();
        async move {
            let reply = if with_capability {
                system
                    .call_method(
                        Some(BLUEZ),
                        "/org/bluez",
                        Some(AGENT_MANAGER),
                        method,
                        &(&path, AGENT_CAPABILITY),
                    )
                    .await
            } else {
                system
                    .call_method(
                        Some(BLUEZ),
                        "/org/bluez",
                        Some(AGENT_MANAGER),
                        method,
                        &(&path,),
                    )
                    .await
            };
            tolerate_repeats(reply)
        }
    };
    if wanted {
        call("RegisterAgent", true).await?;
        call("RequestDefaultAgent", false).await
    } else {
        call("UnregisterAgent", false).await
    }
}

async fn broadcast(system: Connection, mut broadcasts: mpsc::Receiver<(ReportKind, Vec<u8>)>) {
    let mut paths = HashMap::new();
    for kind in ReportKind::BOTH {
        paths.insert(kind, app::report_path(kind));
    }
    while let Some((kind, bytes)) = broadcasts.recv().await {
        let Some(path) = paths.get(&kind) else {
            continue;
        };
        let Ok(object) = system
            .object_server()
            .interface::<_, CharacteristicObject>(path.as_str())
            .await
        else {
            continue;
        };
        object.get_mut().await.set_value(bytes);
        if let Err(error) = object
            .get()
            .await
            .value_changed(object.signal_emitter())
            .await
        {
            log::debug!("a broadcast report was not sent: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::test_folder;

    #[test]
    fn a_forgotten_bond_stays_due_until_it_is_removed_and_waits_for_power() {
        const BOND: &str = "/org/bluez/hci0/dev_AA_AA_AA_AA_AA_01";
        let dir = test_folder("due");
        let (shared, _channels) = Shared::new(dir.join("bluetooth.json"));
        let due = || plan(&shared).expect("an adapter").remove;
        let power = |powered: bool| {
            shared.hub().adapter = Some(AdapterSeen {
                powered,
                ..AdapterSeen::default()
            });
        };
        shared.hub().await_claim(BOND, Instant::now(), None);
        power(false);
        assert!(due().is_empty());
        power(true);
        assert_eq!(due(), [BOND]);
        assert_eq!(due(), [BOND]);
        shared.hub().claim_settled(BOND);
        assert!(due().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_attempt_is_made_again_only_after_a_pause() {
        let mut attempts = Attempts::default();
        let start = Instant::now();
        let wanted = || vec!["bond".to_owned()];
        assert_eq!(attempts.fresh(wanted(), start), wanted());
        assert!(attempts.fresh(wanted(), start).is_empty());
        assert_eq!(attempts.fresh(wanted(), start + TRY_AGAIN_AFTER), wanted());
    }
}
