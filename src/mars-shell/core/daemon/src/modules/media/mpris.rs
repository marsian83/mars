use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use futures_util::StreamExt;
use regex::Regex;
use serde_json::{Map, Value};
use tokio::sync::mpsc;
use zbus::zvariant::OwnedValue;
use zbus::{Connection, MatchRule, MessageStream};

use super::players::{Can, Player, Status};
use crate::util::bus_json::json_of;

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PROXY_PLAYERS: &[&str] = &["org.mpris.MediaPlayer2.playerctld"];
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const ROOT: &str = "org.mpris.MediaPlayer2";
const MICROS_PER_SECOND: f64 = 1e6;
const SIGNAL_QUEUE: usize = 256;
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub(super) enum Event {
    Appeared(Player),
    Vanished(String),
    Status(String, Status),
    Metadata(String, Map<String, Value>),
    Can(String, Can),
    Seeked(String, i64),
}

fn player_instance(bus_name: &str) -> Option<&str> {
    if PROXY_PLAYERS.contains(&bus_name) {
        return None;
    }
    bus_name.strip_prefix(PREFIX)
}

fn meta_of(v: Option<&OwnedValue>) -> Map<String, Value> {
    match v.map(|v| json_of(v)) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

fn can_of(props: &HashMap<String, OwnedValue>, old: &Can) -> Can {
    let b = |k: &str, was: bool| {
        props
            .get(k)
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(was)
    };
    Can {
        play: b("CanPlay", old.play),
        pause: b("CanPause", old.pause),
        next: b("CanGoNext", old.next),
        previous: b("CanGoPrevious", old.previous),
        seek: b("CanSeek", old.seek),
    }
}

pub(super) async fn connected() -> zbus::Result<Connection> {
    zbus::connection::Builder::session()?
        .method_timeout(ANSWERS_WITHIN)
        .build()
        .await
}

async fn properties(
    conn: &Connection,
    name: &str,
) -> zbus::Result<zbus::fdo::PropertiesProxy<'static>> {
    zbus::fdo::PropertiesProxy::builder(conn)
        .destination(name.to_string())?
        .path(PATH)?
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
}

async fn fetch(conn: &Connection, instance: &str) -> Option<Player> {
    let props = properties(conn, &format!("{PREFIX}{instance}"))
        .await
        .ok()?;
    let all = props
        .get_all(zbus::names::InterfaceName::from_static_str_unchecked(
            PLAYER,
        ))
        .await
        .ok()?;
    let status = all
        .get("PlaybackStatus")
        .and_then(|v| <&str>::try_from(v).ok())
        .map_or(Status::Stopped, Status::from);
    Some(Player {
        instance: instance.to_string(),
        status,
        meta: meta_of(all.get("Metadata")),
        can: can_of(&all, &Can::default()),
    })
}

pub(super) async fn call(conn: &Connection, instance: &str, method: &str) -> zbus::Result<()> {
    conn.call_method(
        Some(format!("{PREFIX}{instance}")),
        PATH,
        Some(PLAYER),
        method,
        &(),
    )
    .await
    .map(drop)
}

pub(super) async fn set_position(
    conn: &Connection,
    instance: &str,
    track_id: &str,
    position: f64,
) -> zbus::Result<()> {
    let track = zbus::zvariant::ObjectPath::try_from(track_id)?;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Python's int() of a position in µs: toward zero, and any track's length fits"
    )]
    let micros = (position * MICROS_PER_SECOND).trunc() as i64;
    conn.call_method(
        Some(format!("{PREFIX}{instance}")),
        PATH,
        Some(PLAYER),
        "SetPosition",
        &(track, micros),
    )
    .await
    .map(drop)
}

pub(super) async fn position(conn: &Connection, instance: &str) -> Option<f64> {
    let props = properties(conn, &format!("{PREFIX}{instance}"))
        .await
        .ok()?;
    let v = props
        .get(
            zbus::names::InterfaceName::from_static_str_unchecked(PLAYER),
            "Position",
        )
        .await
        .ok()?;
    let micros = i64::try_from(&v)
        .ok()
        .or_else(|| u64::try_from(&v).ok().and_then(|x| i64::try_from(x).ok()))?;
    Some(micros as f64 / MICROS_PER_SECOND)
}

pub(super) async fn endpoint_pid(conn: &Connection, instance: &str) -> Option<u32> {
    let reply = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "GetConnectionUnixProcessID",
            &(format!("{PREFIX}{instance}"),),
        )
        .await
        .ok()?;
    reply.body().deserialize::<u32>().ok()
}

pub(super) async fn own_identity(conn: &Connection, instance: &str) -> Option<String> {
    let props = properties(conn, &format!("{PREFIX}{instance}"))
        .await
        .ok()?;
    let identity = props
        .get(
            zbus::names::InterfaceName::from_static_str_unchecked(ROOT),
            "Identity",
        )
        .await
        .ok()?;
    let identity = <&str>::try_from(&identity).ok()?;
    (!identity.is_empty()).then(|| identity.to_string())
}

#[must_use]
pub(super) fn shown_identity(instance: &str, own: Option<String>) -> String {
    let name = own.unwrap_or_else(|| py_capitalize(instance.split('.').next().unwrap_or(instance)));
    let name = vendor_prefix().replace(&name, "");
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn vendor_prefix() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"^Mozilla\s+").expect("a valid pattern"))
}

fn py_capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), c.as_str().to_lowercase()),
        None => String::new(),
    }
}

fn rule(member: &str, interface: &str) -> zbus::Result<MatchRule<'static>> {
    let builder = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(interface.to_string())?
        .member(member.to_string())?;
    let builder = if member == "NameOwnerChanged" {
        builder.arg0ns(ROOT)?
    } else {
        builder.path(PATH)?
    };
    Ok(builder.build())
}

async fn signals(conn: &Connection, member: &str, interface: &str) -> zbus::Result<MessageStream> {
    MessageStream::for_match_rule(rule(member, interface)?, conn, Some(SIGNAL_QUEUE)).await
}

struct Forwarder {
    conn: Connection,
    events: mpsc::UnboundedSender<Event>,
    instances_by_owner: HashMap<String, Vec<String>>,
    cans: HashMap<String, Can>,
}

impl Forwarder {
    fn send_if_listening(&self, event: Event) {
        if self.events.send(event).is_err() {
            log::debug!("media: an MPRIS change after the module stopped");
        }
    }

    fn instances_of(&self, owner: &str) -> Vec<String> {
        self.instances_by_owner
            .get(owner)
            .cloned()
            .unwrap_or_default()
    }

    async fn name_owner_changed(&mut self, name: &str, old: &str, new: &str) {
        let Some(instance) = player_instance(name) else {
            return;
        };
        if !old.is_empty() {
            if let Some(instances) = self.instances_by_owner.get_mut(old) {
                instances.retain(|i| i != instance);
            }
            self.cans.remove(instance);
            self.send_if_listening(Event::Vanished(instance.to_string()));
        }
        if new.is_empty() {
            return;
        }
        self.instances_by_owner
            .entry(new.to_string())
            .or_default()
            .push(instance.to_string());
        self.appeared(instance).await;
    }

    async fn appeared(&mut self, instance: &str) {
        if let Some(player) = fetch(&self.conn, instance).await {
            self.cans.insert(instance.to_string(), player.can.clone());
            self.send_if_listening(Event::Appeared(player));
        }
    }

    async fn properties_changed(
        &mut self,
        owner: &str,
        changed: &HashMap<String, OwnedValue>,
        values_sent: bool,
    ) {
        for instance in self.instances_of(owner) {
            if !self.cans.contains_key(&instance) {
                self.appeared(&instance).await;
                continue;
            }
            if !values_sent {
                if let Some(player) = fetch(&self.conn, &instance).await {
                    self.cans.insert(instance.clone(), player.can.clone());
                    self.send_if_listening(Event::Metadata(instance.clone(), player.meta));
                    self.send_if_listening(Event::Status(instance.clone(), player.status));
                    self.send_if_listening(Event::Can(instance, player.can));
                }
                continue;
            }
            self.changed_values(instance, changed);
        }
    }

    fn changed_values(&mut self, instance: String, changed: &HashMap<String, OwnedValue>) {
        if let Some(status) = changed
            .get("PlaybackStatus")
            .and_then(|v| <&str>::try_from(v).ok())
        {
            self.send_if_listening(Event::Status(instance.clone(), Status::from(status)));
        }
        if changed.contains_key("Metadata") {
            self.send_if_listening(Event::Metadata(
                instance.clone(),
                meta_of(changed.get("Metadata")),
            ));
        }
        let old = self.cans.get(&instance).cloned().unwrap_or_default();
        let can = can_of(changed, &old);
        if can != old {
            self.cans.insert(instance.clone(), can.clone());
            self.send_if_listening(Event::Can(instance, can));
        }
    }

    async fn forward(&mut self, msg: &zbus::Message) {
        let header = msg.header();
        let member = header.member().map(ToString::to_string).unwrap_or_default();
        let sender = header.sender().map(ToString::to_string).unwrap_or_default();
        match member.as_str() {
            "NameOwnerChanged" => {
                if let Ok((name, old, new)) = msg.body().deserialize::<(String, String, String)>() {
                    self.name_owner_changed(&name, &old, &new).await;
                }
            }
            "PropertiesChanged" => {
                let Ok((interface, changed, invalidated)) =
                    msg.body()
                        .deserialize::<(String, HashMap<String, OwnedValue>, Vec<String>)>()
                else {
                    return;
                };
                if interface == PLAYER {
                    self.properties_changed(&sender, &changed, invalidated.is_empty())
                        .await;
                }
            }
            "Seeked" => {
                if let Ok((position,)) = msg.body().deserialize::<(i64,)>() {
                    for instance in self.instances_of(&sender) {
                        self.send_if_listening(Event::Seeked(instance, position));
                    }
                }
            }
            _ => {}
        }
    }
}

pub(super) async fn watch(
    conn: Connection,
) -> zbus::Result<(Vec<Player>, mpsc::UnboundedReceiver<Event>)> {
    let mut owners_s = signals(&conn, "NameOwnerChanged", "org.freedesktop.DBus").await?;
    let mut props_s = signals(
        &conn,
        "PropertiesChanged",
        "org.freedesktop.DBus.Properties",
    )
    .await?;
    let mut seeked_s = signals(&conn, "Seeked", PLAYER).await?;
    let dbus = zbus::fdo::DBusProxy::new(&conn).await?;
    let mut instances_by_owner: HashMap<String, Vec<String>> = HashMap::new();
    let mut found = Vec::new();
    for name in dbus.list_names().await? {
        let Some(instance) = player_instance(name.as_str()) else {
            continue;
        };
        if let Ok(owner) = dbus.get_name_owner(name.as_ref()).await {
            instances_by_owner
                .entry(owner.to_string())
                .or_default()
                .push(instance.to_string());
        }
        if let Some(player) = fetch(&conn, instance).await {
            found.push(player);
        }
    }
    let (tx, rx) = mpsc::unbounded_channel();
    let mut forwarder = Forwarder {
        cans: found
            .iter()
            .map(|p| (p.instance.clone(), p.can.clone()))
            .collect(),
        conn,
        events: tx,
        instances_by_owner,
    };
    tokio::spawn(async move {
        loop {
            let msg = tokio::select! {
                m = owners_s.next() => m,
                m = props_s.next() => m,
                m = seeked_s.next() => m,
                () = forwarder.events.closed() => break,
            };
            let Some(Ok(msg)) = msg else { break };
            forwarder.forward(&msg).await;
        }
    });
    Ok((found, rx))
}
