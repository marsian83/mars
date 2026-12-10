use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::time;
use zbus::Connection;
use zbus::connection;
use zbus::zvariant::DynamicType;
use zbus::zvariant::ObjectPath;
use zbus::zvariant::OwnedObjectPath;
use zbus::zvariant::Type;
use zbus::zvariant::Value;

use super::agent::AGENT_PATH;
use super::agent::Agent;
use super::listing::DEVICE;
use super::listing::NETWORK;
use super::listing::Objects;
use super::listing::STATION;

const IWD: &str = "net.connman.iwd";
const OBJECT_MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const AGENT_MANAGER: &str = "net.connman.iwd.AgentManager";
const AGENT_MANAGER_PATH: &str = "/net/connman/iwd";
const ALREADY_EXISTS: &str = "AlreadyExists";
const CALL_WITHIN: Duration = Duration::from_secs(5);

pub(super) enum Fault {
    Named(String),
    TimedOut,
    Lost,
}

impl From<zbus::Error> for Fault {
    fn from(error: zbus::Error) -> Self {
        match error {
            zbus::Error::MethodError(name, _, _) => {
                let name = name.as_str();
                Self::Named(name.rsplit('.').next().unwrap_or(name).to_owned())
            }
            _ => Self::Lost,
        }
    }
}

async fn within<T>(
    limit: Duration,
    work: impl Future<Output = zbus::Result<T>>,
) -> Result<T, Fault> {
    Ok(time::timeout(limit, work)
        .await
        .map_err(|_| Fault::TimedOut)??)
}

struct Method<'a> {
    path: &'a str,
    interface: &'a str,
    name: &'a str,
}

impl<'a> Method<'a> {
    fn new(path: &'a str, interface: &'a str, name: &'a str) -> Self {
        Self {
            path,
            interface,
            name,
        }
    }
}

async fn call<B, R>(
    bus: &Connection,
    method: Method<'_>,
    body: &B,
    limit: Duration,
) -> Result<R, Fault>
where
    B: Serialize + DynamicType,
    R: DeserializeOwned + Type,
{
    let reply = within(
        limit,
        bus.call_method(
            Some(IWD),
            method.path,
            Some(method.interface),
            method.name,
            body,
        ),
    )
    .await?;
    Ok(reply.body().deserialize()?)
}

pub(super) async fn open(agent: Agent) -> Result<Connection, Fault> {
    let builder =
        connection::Builder::system().and_then(|builder| builder.serve_at(AGENT_PATH, agent))?;
    within(CALL_WITHIN, builder.build()).await
}

pub(super) async fn objects(bus: &Connection) -> Result<Objects, Fault> {
    call(
        bus,
        Method::new("/", OBJECT_MANAGER, "GetManagedObjects"),
        &(),
        CALL_WITHIN,
    )
    .await
}

pub(super) async fn ordered_networks(
    bus: &Connection,
    station: &str,
) -> Result<Vec<(OwnedObjectPath, i16)>, Fault> {
    call(
        bus,
        Method::new(station, STATION, "GetOrderedNetworks"),
        &(),
        CALL_WITHIN,
    )
    .await
}

pub(super) async fn scan(bus: &Connection, station: &str) -> Result<(), Fault> {
    call(bus, Method::new(station, STATION, "Scan"), &(), CALL_WITHIN).await
}

pub(super) async fn disconnect(bus: &Connection, station: &str) -> Result<(), Fault> {
    call(
        bus,
        Method::new(station, STATION, "Disconnect"),
        &(),
        CALL_WITHIN,
    )
    .await
}

pub(super) async fn connect(bus: &Connection, network: &str, limit: Duration) -> Result<(), Fault> {
    call(bus, Method::new(network, NETWORK, "Connect"), &(), limit).await
}

pub(super) async fn power_on(bus: &Connection, device: &str) -> Result<(), Fault> {
    let body = (DEVICE, "Powered", Value::from(true));
    call(
        bus,
        Method::new(device, PROPERTIES, "Set"),
        &body,
        CALL_WITHIN,
    )
    .await
}

pub(super) async fn register_agent(bus: &Connection) -> Result<(), Fault> {
    let agent = ObjectPath::from_static_str_unchecked(AGENT_PATH);
    let register = Method::new(AGENT_MANAGER_PATH, AGENT_MANAGER, "RegisterAgent");
    let registered = call(bus, register, &(agent,), CALL_WITHIN).await;
    match registered {
        Err(Fault::Named(name)) if name == ALREADY_EXISTS => Ok(()),
        registered => registered,
    }
}
