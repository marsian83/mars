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
use crate::bluez::DEVICE;
use crate::bluez::Properties;
use crate::bluez::SOUND_PROFILES;
use crate::bluez::TRANSPORT;
use crate::bluez::adapter_of;
use crate::bluez::advert;
use crate::bluez::advert::Calling;
use crate::bluez::app;
use crate::bluez::app::CharacteristicObject;
use crate::bluez::device_seen;
use crate::bluez::devices_of;
use crate::bluez::objects;
use crate::bluez::tolerate_repeats;
use crate::bluez::transports_of;
use crate::gatt::ReportKind;
use crate::shared::Shared;

const CHECK_EVERY: Duration = Duration::from_secs(1);
const REGISTER_AGAIN_AFTER: Duration = Duration::from_secs(30);
const AGENT_CAPABILITY: &str = "DisplayYesNo";
const TRY_AGAIN_AFTER: Duration = Duration::from_secs(5);
const TRUST: &str = "trust ";
const HUSH: &str = "hush ";

#[derive(Debug, Default)]
struct Doing {
    calling: Calling,
    agent: bool,
    tried_register: Option<Instant>,
    tried: HashMap<String, Instant>,
}

impl Doing {
    fn fresh_attempts(&mut self, wanted: Vec<String>, now: Instant) -> Vec<String> {
        self.tried.retain(|what, at| {
            wanted.contains(what) && now.saturating_duration_since(*at) < TRY_AGAIN_AFTER
        });
        wanted
            .into_iter()
            .filter(|what| {
                let fresh = !self.tried.contains_key(what);
                if fresh {
                    self.tried.insert(what.clone(), now);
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
        mut added,
        mut removed,
    } = streams;
    loop {
        tokio::select! {
            Some(_) = owners.next() => {
                log::info!("bluetoothd changed hands; the Bluetooth pointer starts over");
                shared.hub().bluez_restarted();
                shared.changed(&shared.hub());
                restarted.notify_one();
            }
            Some(Ok(message)) = changes.next() => device_changed(&shared, &message),
            Some(Ok(message)) = added.next() => device_added(&shared, &message),
            Some(Ok(message)) = removed.next() => device_removed(&shared, &message),
            else => return,
        }
    }
}

async fn keep_in_step(system: &Connection, shared: &Shared, restarted: &Notify) {
    let mut doing = Doing::default();
    sync(system, shared, &mut doing).await;
    let mut tick = tokio::time::interval(CHECK_EVERY);
    loop {
        tokio::select! {
            () = restarted.notified() => {
                doing = Doing::default();
                sync(system, shared, &mut doing).await;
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

async fn sync(system: &Connection, shared: &Shared, doing: &mut Doing) {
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
        shared.changed(&hub);
    }
    doing.tried_register = Some(Instant::now());
    match app::register(system, &adapter.path).await {
        Ok(()) => {
            log::info!("the Bluetooth keyboard and mouse are registered with BlueZ");
            shared.hub().registered = true;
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
    hush: Vec<String>,
}

fn plan(shared: &Shared) -> Option<Plan> {
    let now = Instant::now();
    let mut hub = shared.hub();
    hub.pairings.close_if_over(now);
    let adapter = hub.adapter.as_ref()?.path.clone();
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
    let remove: Vec<String> = hub
        .unclaimed
        .iter()
        .filter(|(_, deadline)| **deadline <= now)
        .map(|(path, _)| path.clone())
        .collect();
    for path in &remove {
        hub.unclaimed.remove(path);
    }
    let trust = hub
        .devices
        .iter()
        .filter(|(_, device)| device.bonded && hub.routes.owners().contains_key(&device.address))
        .map(|(path, device)| (path, device.trusted, hub.sound_allowed(path)))
        .filter(|(_, trusted, allowed)| trusted != allowed)
        .map(|(path, _, allowed)| (path.clone(), allowed))
        .collect();
    let mut hush: Vec<String> = hub
        .sounding
        .iter()
        .filter_map(|transport| hub.device_of(transport))
        .filter(|path| !hub.sound_allowed(path))
        .collect();
    hush.dedup();
    Some(Plan {
        adapter,
        calling,
        agent,
        remove,
        trust,
        hush,
    })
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
    guard_sound(system, &plan.trust, &plan.hush, doing).await;
    for path in plan.remove {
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

async fn guard_sound(
    system: &Connection,
    trust: &[(String, bool)],
    hush_paths: &[String],
    doing: &mut Doing,
) {
    let wanted = trust
        .iter()
        .map(|(path, trusted)| format!("{TRUST}{trusted} {path}"))
        .chain(hush_paths.iter().map(|path| format!("{HUSH}{path}")))
        .collect();
    for what in doing.fresh_attempts(wanted, Instant::now()) {
        if let Some(path) = what.strip_prefix(HUSH) {
            hush(system, path).await;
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

async fn hush(system: &Connection, path: &str) {
    log::info!("a paired device started its sound here over Bluetooth; disconnecting it");
    for profile in SOUND_PROFILES {
        let call = system
            .call_method(
                Some(BLUEZ),
                path,
                Some(DEVICE),
                "DisconnectProfile",
                &(*profile,),
            )
            .await;
        if let Err(error) = call {
            log::debug!("disconnecting {profile}: {error}");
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
