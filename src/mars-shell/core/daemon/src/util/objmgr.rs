use std::collections::{BTreeMap, HashMap};
use std::env;
use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{Map, Value};
use tokio::sync::mpsc;
use zbus::names::UniqueName;
use zbus::proxy::MethodFlags;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::{Connection, MatchRule, Message, MessageStream};

use crate::util::bus_json::json_of;
use crate::util::name_owner::{self, Watched};

pub type Objects = BTreeMap<String, BTreeMap<String, Map<String, Value>>>;

pub type Update = Option<Objects>;

type Properties = HashMap<String, OwnedValue>;
type Interfaces = HashMap<String, Properties>;
type Managed = HashMap<OwnedObjectPath, Interfaces>;

const OWNER_SIGNAL_QUEUE: usize = 64;
const OBJECT_SIGNAL_QUEUE: usize = 1024;
const BURST_GAP: Duration = Duration::from_millis(5);
const ROOT: &str = "/";
const OBJECT_MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
pub const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

fn json_properties(properties: &Properties) -> Map<String, Value> {
    properties
        .iter()
        .map(|(name, value)| (name.clone(), json_of(value)))
        .collect()
}

pub async fn system_bus() -> zbus::Result<Connection> {
    match env::var("DBUS_SYSTEM_BUS_ADDRESS") {
        Ok(address) if !address.is_empty() => {
            zbus::connection::Builder::address(address.as_str())?
                .build()
                .await
        }
        _ => Connection::system().await,
    }
}

pub async fn managed_objects(
    connection: &Connection,
    service: &str,
    root: &str,
) -> zbus::Result<Objects> {
    let proxy = plain(connection, service, root, OBJECT_MANAGER).await?;
    let reply = proxy
        .call_with_flags::<_, _, Managed>("GetManagedObjects", MethodFlags::NoAutoStart.into(), &())
        .await?;
    let mut out = Objects::new();
    for (path, interfaces) in reply.unwrap_or_default() {
        let interfaces = interfaces
            .iter()
            .map(|(interface, properties)| (interface.clone(), json_properties(properties)))
            .collect();
        out.insert(path.to_string(), interfaces);
    }
    Ok(out)
}

struct Signals {
    owners: MessageStream,
    added: MessageStream,
    removed: MessageStream,
    changed: MessageStream,
}

impl Signals {
    async fn listen(connection: &Connection, service: &'static str) -> zbus::Result<Signals> {
        let stream = |interface: &'static str, member: &'static str| async move {
            let rule = MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .sender(service)?
                .interface(interface)?
                .member(member)?
                .build();
            MessageStream::for_match_rule(rule, connection, Some(OBJECT_SIGNAL_QUEUE)).await
        };
        Ok(Signals {
            owners: name_owner::stream(connection, Watched::Name(service), OWNER_SIGNAL_QUEUE)
                .await?,
            added: stream(OBJECT_MANAGER, "InterfacesAdded").await?,
            removed: stream(OBJECT_MANAGER, "InterfacesRemoved").await?,
            changed: stream(PROPERTIES, "PropertiesChanged").await?,
        })
    }

    async fn next(&mut self) -> Option<zbus::Result<Message>> {
        tokio::select! {
            msg = self.owners.next() => msg,
            msg = self.added.next() => msg,
            msg = self.removed.next() => msg,
            msg = self.changed.next() => msg,
        }
    }

    async fn next_in_burst(&mut self) -> Option<Message> {
        tokio::select! {
            biased;
            msg = self.owners.next() => msg?.ok(),
            msg = self.added.next() => msg?.ok(),
            msg = self.removed.next() => msg?.ok(),
            msg = self.changed.next() => msg?.ok(),
            () = tokio::time::sleep(BURST_GAP) => None,
        }
    }
}

pub async fn mirror(
    connection: Connection,
    service: &'static str,
) -> zbus::Result<mpsc::UnboundedReceiver<Update>> {
    mirror_at(connection, service, ROOT).await
}

pub async fn mirror_at(
    connection: Connection,
    service: &'static str,
    root: &'static str,
) -> zbus::Result<mpsc::UnboundedReceiver<Update>> {
    let mut signals = Signals::listen(&connection, service).await?;
    let (updates, receiver) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let owner = name_owner::current(&connection, service).await;
        let model = match owner {
            Some(_) => managed_objects(&connection, service, root).await.ok(),
            None => None,
        };
        let mut mirrored = Mirrored { model, owner };
        if updates.send(mirrored.model.clone()).is_err() {
            return;
        }
        while let Some(Ok(msg)) = signals.next().await {
            let mut heard = apply(&connection, service, root, &mut mirrored, &msg).await;
            while let Some(msg) = signals.next_in_burst().await {
                heard |= apply(&connection, service, root, &mut mirrored, &msg).await;
            }
            if heard && updates.send(mirrored.model.clone()).is_err() {
                break;
            }
        }
    });
    Ok(receiver)
}

struct Mirrored {
    model: Update,
    owner: Option<String>,
}

impl Mirrored {
    fn sent_by_owner(&self, msg: &Message) -> bool {
        let header = msg.header();
        let sender = header.sender().map(UniqueName::as_str);
        sender.is_some() && sender == self.owner.as_deref()
    }
}

async fn apply(
    connection: &Connection,
    service: &str,
    root: &str,
    mirrored: &mut Mirrored,
    msg: &Message,
) -> bool {
    let header = msg.header();
    let member = header.member().map(ToString::to_string).unwrap_or_default();
    if member == "NameOwnerChanged" {
        let Some(change) = name_owner::changed(msg) else {
            return false;
        };
        mirrored.owner = change.owner();
        mirrored.model = match mirrored.owner {
            Some(_) => Some(
                managed_objects(connection, service, root)
                    .await
                    .unwrap_or_default(),
            ),
            None => None,
        };
        return true;
    }
    if !mirrored.sent_by_owner(msg) {
        return false;
    }
    let model = &mut mirrored.model;
    match member.as_str() {
        "InterfacesAdded" => interfaces_added(model, msg),
        "InterfacesRemoved" => interfaces_removed(model, msg),
        "PropertiesChanged" => properties_changed(model, msg),
        _ => return false,
    }
    true
}

fn interfaces_added(model: &mut Update, msg: &Message) {
    let Ok((path, interfaces)) = msg.body().deserialize::<(OwnedObjectPath, Interfaces)>() else {
        return;
    };
    let objects = model.get_or_insert_with(Objects::new);
    let object = objects.entry(path.to_string()).or_default();
    for (interface, properties) in &interfaces {
        object.insert(interface.clone(), json_properties(properties));
    }
}

fn interfaces_removed(model: &mut Update, msg: &Message) {
    let Ok((path, interfaces)) = msg.body().deserialize::<(OwnedObjectPath, Vec<String>)>() else {
        return;
    };
    let Some(objects) = model.as_mut() else {
        return;
    };
    let Some(object) = objects.get_mut(path.as_str()) else {
        return;
    };
    for interface in interfaces {
        object.remove(&interface);
    }
    if object.is_empty() {
        objects.remove(path.as_str());
    }
}

fn properties_changed(model: &mut Update, msg: &Message) {
    let Some(path) = msg.header().path().map(ToString::to_string) else {
        return;
    };
    let Ok((interface, set, invalidated)) = msg
        .body()
        .deserialize::<(String, Properties, Vec<String>)>()
    else {
        return;
    };
    let Some(properties) = model
        .as_mut()
        .and_then(|objects| objects.get_mut(&path))
        .and_then(|object| object.get_mut(&interface))
    else {
        return;
    };
    for (name, value) in &set {
        properties.insert(name.clone(), json_of(value));
    }
    for name in invalidated {
        properties.remove(&name);
    }
}

pub async fn get<B: serde::de::DeserializeOwned + zbus::zvariant::Type>(
    connection: &Connection,
    service: &str,
    path: &str,
    interface: &str,
    method: &str,
) -> zbus::Result<B> {
    let proxy = plain(connection, service, path, interface).await?;
    let reply: Option<B> = proxy
        .call_with_flags(method, MethodFlags::NoAutoStart.into(), &())
        .await?;
    reply.ok_or_else(|| zbus::Error::Failure("no reply".into()))
}

pub async fn plain(
    connection: &Connection,
    service: &str,
    path: &str,
    interface: &str,
) -> zbus::Result<zbus::Proxy<'static>> {
    zbus::proxy::Builder::<zbus::Proxy<'static>>::new(connection)
        .destination(service.to_string())?
        .path(path.to_string())?
        .interface(interface.to_string())?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
}
