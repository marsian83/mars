use std::collections::HashMap;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use jiff::tz::TimeZone;
use serde_json::Map;
use tokio::sync::mpsc;
use zbus::proxy::MethodFlags;
use zbus::zvariant::OwnedValue;
use zbus::{Connection, MatchRule, Message, MessageStream};

use super::bridge::{self, IFACE, PATH};
use super::services::Presence;
use super::view::Service;
use super::{Daemon, DaemonProps, Ev, Reader};
use crate::module::Ctx;
use crate::options::Profile;
use crate::util::bus_json::json_of;
use crate::util::machine_zone::REGION_TOPIC;
use crate::util::name_owner::{self, Watched};
use crate::util::send_if_listening;

const PREFIX: &str = "org.mars.Inbox.";
const DEMO: &str = "org.mars.Inbox.Demo";
const NOTIFY: &str = "notify";
const UNTIL_MIDNIGHT_UNKNOWN: Duration = Duration::from_hours(1);
const OWNER_CHANGES_QUEUED: usize = 256;
const PROPERTY_CHANGES_QUEUED: usize = 1024;
const SIGNALS_QUEUED: usize = 4096;

type PropertiesChanged = (String, HashMap<String, OwnedValue>, Vec<String>);

struct Streams {
    owners: MessageStream,
    changes: MessageStream,
    signals: MessageStream,
}

impl Streams {
    async fn subscribe(conn: &Connection) -> anyhow::Result<Streams> {
        let props_rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.DBus.Properties")?
            .member("PropertiesChanged")?
            .path(PATH)?
            .arg(0, IFACE)?
            .build();
        let signals_rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(IFACE)?
            .path(PATH)?
            .build();
        Ok(Streams {
            owners: name_owner::stream(
                conn,
                Watched::Namespace("org.mars.Inbox"),
                OWNER_CHANGES_QUEUED,
            )
            .await?,
            changes: MessageStream::for_match_rule(props_rule, conn, Some(PROPERTY_CHANGES_QUEUED))
                .await?,
            signals: MessageStream::for_match_rule(signals_rule, conn, Some(SIGNALS_QUEUED))
                .await?,
        })
    }
}

struct Discovery {
    show_demo: bool,
    generation: u64,
}

impl Discovery {
    fn wanted(&self, bus: &str) -> bool {
        bus.len() > PREFIX.len() && bus.starts_with(PREFIX) && (self.show_demo || bus != DEMO)
    }

    fn add(&mut self, reader: &mut Reader, bus: String, owner: String) {
        self.generation += 1;
        let name = bus[PREFIX.len()..].to_string();
        reader.watching.forget(&name);
        reader.daemons.insert(
            name.clone(),
            Daemon {
                service: Service {
                    name: name.clone(),
                    bus: bus.clone(),
                    props: Map::new(),
                },
                owner,
                generation: self.generation,
            },
        );
        let (conn, tx, generation) = (reader.conn.clone(), reader.tx.clone(), self.generation);
        reader.ctx.spawn(async move {
            let got = daemon_props(&conn, &bus).await;
            send_if_listening(
                &tx,
                Ev::Asked {
                    service: name,
                    generation,
                    got,
                },
            );
        });
    }

    fn owner_changed(&mut self, reader: &mut Reader, msg: &Message) {
        let Ok((name, _old, new)) = msg.body().deserialize::<(String, String, String)>() else {
            return;
        };
        if !self.wanted(&name) {
            return;
        }
        let short = name[PREFIX.len()..].to_string();
        if new.is_empty() {
            if reader.daemons.remove(&short).is_some() {
                reader.watching.forget(&short);
                reader.service_changed(&short, Presence::Gone);
            }
        } else {
            self.add(reader, name, new);
            reader.service_changed(&short, Presence::Here);
        }
    }
}

fn sender_of(msg: &Message) -> String {
    msg.header()
        .sender()
        .map(ToString::to_string)
        .unwrap_or_default()
}

impl Reader {
    fn daemon_name_of(&self, sender: &str) -> Option<String> {
        self.daemons
            .values()
            .find(|d| !d.owner.is_empty() && d.owner == sender)
            .map(|d| d.service.name.clone())
    }

    fn properties_changed(&mut self, msg: &Message) {
        let Ok((_iface, set, invalidated)) = msg.body().deserialize::<PropertiesChanged>() else {
            return;
        };
        let Some(name) = self.daemon_name_of(&sender_of(msg)) else {
            return;
        };
        let daemon = self
            .daemons
            .get_mut(&name)
            .expect("a found daemon is listed");
        for (k, v) in &set {
            daemon.service.props.insert(k.clone(), json_of(v));
        }
        for k in invalidated {
            daemon.service.props.remove(&k);
        }
        self.service_changed(&name, Presence::Here);
    }

    fn daemon_signal(&mut self, msg: &Message) {
        let Some(name) = self.daemon_name_of(&sender_of(msg)) else {
            return;
        };
        let Some(member) = msg.header().member().map(ToString::to_string) else {
            return;
        };
        if let Some(args) = bridge::signal_args(msg) {
            self.signal(&name, &member, &args);
        }
    }

    fn received(&mut self, ev: Ev) {
        match ev {
            Ev::Asked {
                service,
                generation,
                got,
            } => {
                let Some(daemon) = self
                    .daemons
                    .get_mut(&service)
                    .filter(|d| d.generation == generation)
                else {
                    return;
                };
                if let Some(DaemonProps { owner, props }) = got {
                    daemon.owner = owner;
                    daemon.service.props = props;
                    self.service_changed(&service, Presence::Here);
                }
            }
            Ev::Answer(tag, answer) => self.answer(tag, answer),
            Ev::Tile(came) => self.tile_came(&came),
            Ev::Qr { name, code, rows } => self.qr_came(name, code, rows),
            Ev::AccountDone {
                id,
                name,
                removing,
                ok,
            } => self.account_done(&id, &name, removing, ok),
            Ev::Acted {
                acted,
                answer,
                reply,
            } => self.acted(acted, answer, reply),
            Ev::Details { key, answer, reply } => self.details_came(&key, answer, reply),
            Ev::PauseToast { id } => self.pause_toast_posted(id),
            Ev::FirstFrame {
                key,
                sending,
                still,
            } => self.first_frame_made(&key, &sending, &still),
            Ev::SavePicked { key, id } => self.save_picked(&key, &id),
        }
    }
}

async fn daemon_props(conn: &Connection, bus: &str) -> Option<DaemonProps> {
    let dbus = zbus::fdo::DBusProxy::new(conn).await.ok()?;
    let owner = dbus
        .get_name_owner(zbus::names::BusName::try_from(bus.to_string()).ok()?)
        .await
        .ok()?
        .to_string();
    let proxy = crate::util::objmgr::plain(conn, bus, PATH, "org.freedesktop.DBus.Properties")
        .await
        .ok()?;
    let props: Option<HashMap<String, OwnedValue>> = proxy
        .call_with_flags("GetAll", MethodFlags::NoAutoStart.into(), &(IFACE,))
        .await
        .ok()?;
    let props = props
        .unwrap_or_default()
        .iter()
        .map(|(k, v)| (k.clone(), json_of(v)))
        .collect();
    Some(DaemonProps { owner, props })
}

fn next_midnight(tz: &TimeZone) -> tokio::time::Instant {
    let now = jiff::Timestamp::now().to_zoned(tz.clone());
    let next = now.date().tomorrow().ok().and_then(|d| {
        tz.to_ambiguous_zoned(d.to_datetime(jiff::civil::Time::midnight()))
            .compatible()
            .ok()
    });
    let until = next
        .map(|z| (z.timestamp().as_second() - now.timestamp().as_second()).max(1))
        .and_then(|seconds| u64::try_from(seconds).ok())
        .map_or(UNTIL_MIDNIGHT_UNKNOWN, Duration::from_secs);
    tokio::time::Instant::now() + until
}

async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at.into()).await,
        None => std::future::pending().await,
    }
}

pub(super) async fn run(ctx: Ctx) -> anyhow::Result<()> {
    let conn = Connection::session().await?;
    let (tx, mut rx) = mpsc::unbounded_channel::<Ev>();
    let mut notify = ctx.hub.follow(&[NOTIFY]);
    let mut region = ctx.hub.follow(&[REGION_TOPIC]);
    let mut reader = Reader::new(ctx.clone(), conn.clone(), tx);
    let mut discovery = Discovery {
        show_demo: ctx.opts.profile != Profile::Live,
        generation: 0,
    };
    reader.publish_services();
    reader.publish_recent();
    reader.publish_pause_ask();
    reader.ctx.list("inbox.status", Vec::new());
    let mut streams = Streams::subscribe(&conn).await?;
    for name in zbus::fdo::DBusProxy::new(&conn).await?.list_names().await? {
        if discovery.wanted(name.as_str()) {
            discovery.add(&mut reader, name.to_string(), String::new());
        }
    }
    reader.publish_services();
    let mut shown_rx = ctx.shown();
    let mut at_midnight = next_midnight(&reader.tz);
    loop {
        let due = reader.next_due();
        tokio::select! {
            m = streams.owners.next() => {
                let Some(Ok(msg)) = m else { anyhow::bail!("the session bus went away") };
                discovery.owner_changed(&mut reader, &msg);
            }
            m = streams.changes.next() => {
                let Some(Ok(msg)) = m else { anyhow::bail!("the session bus went away") };
                reader.properties_changed(&msg);
            }
            m = streams.signals.next() => {
                let Some(Ok(msg)) = m else { anyhow::bail!("the session bus went away") };
                reader.daemon_signal(&msg);
            }
            Some(ev) = rx.recv() => reader.received(ev),
            () = sleep_until(due) => reader.tick(),
            () = tokio::time::sleep_until(at_midnight) => {
                at_midnight = next_midnight(&reader.tz);
                reader.new_day();
            }
            changed = shown_rx.changed() => {
                changed?;
                let shown = shown_rx.borrow().contains("messages");
                reader.window_shown_changed(shown);
            }
            cmd = ctx.cmd() => reader.command(cmd),
            _ = notify.changed_topics() => reader.notify_changed(),
            _ = region.changed_topics() => {
                reader.follow_region();
                at_midnight = next_midnight(&reader.tz);
            }
        }
        reader.follow_watches();
    }
}
