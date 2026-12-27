use std::collections::HashMap;

use futures_util::StreamExt;
use serde_json::{Map, Value};
use tokio::sync::mpsc::UnboundedSender;
use zbus::message::Type as MessageType;
use zbus::names::MemberName;
use zbus::zvariant::Value as Variant;
use zbus::{Connection, MatchRule, MessageStream};

use super::{Watcher, hotspot};
use crate::module::Ctx;
use crate::util::send_if_listening;

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
const APP_NAME: &str = "Personal Hotspot";
const ICON: &str = "network-wireless-hotspot-symbolic";
const UNNAMED: &str = "A device";
const NORMAL_URGENCY: u8 = 1;
const UNTIL_DISMISSED: i32 = 0;
const ALLOW: &str = "allow";
const BLOCK: &str = "block";
const QUEUED_SIGNALS: usize = 64;

pub(super) enum News {
    Rang { mac: String, id: u32 },
    Invoked { id: u32, key: String },
    Closed { id: u32 },
}

pub(super) enum Decision {
    Allow(String),
    Block(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ring {
    Asking,
    Showing(u32),
    PutAwayByHand,
}

struct Rung {
    ring: Ring,
    name: String,
}

pub(super) struct Doorbell {
    conn: Connection,
    rung: HashMap<String, Rung>,
    news: UnboundedSender<News>,
}

pub(super) fn waiting_devices(hotspot: &Map<String, Value>) -> Vec<(String, String)> {
    if hotspot.get("state").and_then(Value::as_str) != Some("on") {
        return Vec::new();
    }
    hotspot
        .get("pending")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|device| {
            let mac = device.get("mac")?.as_str()?.to_string();
            let name = device.get("name").map(name_of).unwrap_or_default();
            Some((mac, name))
        })
        .collect()
}

fn name_of(name: &Value) -> String {
    match name {
        Value::String(text) => text.clone(),
        Value::Null | Value::Bool(false) => String::new(),
        other => other.to_string(),
    }
}

impl Doorbell {
    pub(super) async fn connect(ctx: &Ctx, news: UnboundedSender<News>) -> zbus::Result<Doorbell> {
        let conn = Connection::session().await?;
        let rule = MatchRule::builder()
            .msg_type(MessageType::Signal)
            .interface(NOTIFICATIONS)?
            .path(NOTIFICATIONS_PATH)?
            .build();
        let signals = MessageStream::for_match_rule(rule, &conn, Some(QUEUED_SIGNALS)).await?;
        ctx.spawn(follow_notifications(signals, news.clone()));
        Ok(Doorbell {
            conn,
            rung: HashMap::new(),
            news,
        })
    }

    pub(super) fn ring(&mut self, ctx: &Ctx, waiting: &[(String, String)]) {
        let left: Vec<String> = self
            .rung
            .keys()
            .filter(|mac| !waiting.iter().any(|(waiting_mac, _)| waiting_mac == *mac))
            .cloned()
            .collect();
        for mac in left {
            self.put_away(ctx, &mac);
        }
        for (mac, name) in waiting {
            let ring_again = self
                .rung
                .get(mac)
                .is_none_or(|rung| rung.ring != Ring::PutAwayByHand && rung.name != *name);
            if ring_again {
                self.notify(ctx, mac, name);
            }
        }
    }

    pub(super) fn heard(&mut self, ctx: &Ctx, news: News) -> Option<Decision> {
        match news {
            News::Rang { mac, id } => {
                match self.rung.get_mut(&mac) {
                    Some(rung) if rung.ring != Ring::PutAwayByHand => rung.ring = Ring::Showing(id),
                    _ => self.close(ctx, id),
                }
                None
            }
            News::Invoked { id, key } => {
                let mac = self.mac_of(id)?;
                match key.as_str() {
                    ALLOW => Some(Decision::Allow(mac)),
                    BLOCK => Some(Decision::Block(mac)),
                    _ => None,
                }
            }
            News::Closed { id } => {
                let mac = self.mac_of(id)?;
                if let Some(rung) = self.rung.get_mut(&mac) {
                    rung.ring = Ring::PutAwayByHand;
                }
                None
            }
        }
    }

    fn mac_of(&self, id: u32) -> Option<String> {
        self.rung
            .iter()
            .find(|(_, rung)| rung.ring == Ring::Showing(id))
            .map(|(mac, _)| mac.clone())
    }

    fn notify(&mut self, ctx: &Ctx, mac: &str, name: &str) {
        let rung = self.rung.entry(mac.to_string()).or_insert(Rung {
            ring: Ring::Asking,
            name: String::new(),
        });
        rung.name = name.to_string();
        let conn = self.conn.clone();
        let news = self.news.clone();
        let mac = mac.to_string();
        let summary = format!(
            "{} wants to join",
            if name.is_empty() { UNNAMED } else { name }
        );
        ctx.spawn(async move {
            match ask_to_notify(&conn, &mac, &summary).await {
                Ok(id) => send_if_listening(&news, News::Rang { mac, id }),
                Err(error) => log::warn!("wifi: hotspot doorbell: {error}"),
            }
        });
    }

    fn put_away(&mut self, ctx: &Ctx, mac: &str) {
        if let Some(Rung {
            ring: Ring::Showing(id),
            ..
        }) = self.rung.remove(mac)
        {
            self.close(ctx, id);
        }
    }

    fn close(&self, ctx: &Ctx, id: u32) {
        let conn = self.conn.clone();
        ctx.spawn(async move {
            let closed = conn
                .call_method(
                    Some(NOTIFICATIONS),
                    NOTIFICATIONS_PATH,
                    Some(NOTIFICATIONS),
                    "CloseNotification",
                    &(id,),
                )
                .await;
            if let Err(error) = closed {
                log::warn!("wifi: hotspot doorbell: {error}");
            }
        });
    }
}

async fn ask_to_notify(conn: &Connection, mac: &str, summary: &str) -> zbus::Result<u32> {
    let key = format!("mars-hotspot-{mac}");
    let hints: HashMap<&str, Variant<'_>> = HashMap::from([
        ("urgency", Variant::from(NORMAL_URGENCY)),
        ("category", Variant::from("network")),
        ("x-mars-own", Variant::from(true)),
        (
            "x-canonical-private-synchronous",
            Variant::from(key.as_str()),
        ),
    ]);
    let actions = [ALLOW, "Allow", BLOCK, "Block"];
    let body = (
        APP_NAME,
        0_u32,
        ICON,
        summary,
        mac.to_uppercase(),
        &actions[..],
        hints,
        UNTIL_DISMISSED,
    );
    let reply = conn
        .call_method(
            Some(NOTIFICATIONS),
            NOTIFICATIONS_PATH,
            Some(NOTIFICATIONS),
            "Notify",
            &body,
        )
        .await?;
    reply.body().deserialize::<u32>()
}

async fn follow_notifications(mut signals: MessageStream, news: UnboundedSender<News>) {
    while let Some(Ok(message)) = signals.next().await {
        let header = message.header();
        let heard = match header.member().map(MemberName::as_str) {
            Some("ActionInvoked") => message
                .body()
                .deserialize::<(u32, String)>()
                .ok()
                .map(|(id, key)| News::Invoked { id, key }),
            Some("NotificationClosed") => message
                .body()
                .deserialize::<(u32, u32)>()
                .ok()
                .map(|(id, _reason)| News::Closed { id }),
            _ => None,
        };
        if let Some(heard) = heard
            && news.send(heard).is_err()
        {
            return;
        }
    }
}

impl Watcher {
    pub(super) fn ring_doorbell(&mut self) {
        let waiting = waiting_devices(&self.hotspot.shown);
        if let Some(doorbell) = self.doorbell.as_mut() {
            doorbell.ring(&self.ctx, &waiting);
        }
    }

    pub(super) async fn doorbell_heard(&mut self, news: News) {
        let Some(doorbell) = self.doorbell.as_mut() else {
            return;
        };
        let decided = match doorbell.heard(&self.ctx, news) {
            Some(Decision::Allow(mac)) => hotspot::allow_device(&mac).await,
            Some(Decision::Block(mac)) => hotspot::block_device(&mac).await,
            None => return,
        };
        if let Err(error) = decided {
            log::warn!("wifi: hotspot doorbell: {error}");
        }
        self.publish().await;
    }
}
