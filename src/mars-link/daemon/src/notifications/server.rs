use std::collections::HashMap;
use std::time::Duration;

use tokio::time;
use zbus::Connection;
use zbus::Proxy;
use zbus::fdo::DBusProxy;
use zbus::names::BusName;
use zbus::proxy::CacheProperties;
use zbus::proxy::MethodFlags;
use zbus::proxy::OwnerChangedStream;
use zbus::proxy::SignalStream;
use zbus::zvariant::Value;

use super::note::LaptopNote;
use crate::desktop_notice::APP_NAME;
use crate::desktop_notice::ICON;

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
const NO_EXPIRY_OF_OURS: i32 = -1;
const ANSWER_WAIT: Duration = Duration::from_secs(5);
const LOW_URGENCY: u8 = 0;
const NORMAL_URGENCY: u8 = 1;
const CHAT_CATEGORY: &str = "im.received";
const REPLY_ERROR_HINT: &str = "x-mars-reply-error";

pub(crate) struct Signals {
    pub(crate) invoked: SignalStream<'static>,
    pub(crate) replied: SignalStream<'static>,
    pub(crate) closed: SignalStream<'static>,
}

#[derive(Clone)]
pub(crate) struct Server {
    proxy: Proxy<'static>,
    bus: Connection,
}

impl Server {
    pub(crate) async fn connect(bus: &Connection) -> zbus::Result<Self> {
        let proxy = zbus::proxy::Builder::new(bus)
            .destination(NOTIFICATIONS)?
            .path(NOTIFICATIONS_PATH)?
            .interface(NOTIFICATIONS)?
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        Ok(Self {
            proxy,
            bus: bus.clone(),
        })
    }

    pub(crate) async fn signals(&self) -> zbus::Result<Signals> {
        Ok(Signals {
            invoked: self.proxy.receive_signal("ActionInvoked").await?,
            replied: self.proxy.receive_signal("NotificationReplied").await?,
            closed: self.proxy.receive_signal("NotificationClosed").await?,
        })
    }

    pub(crate) async fn owner_changes(&self) -> zbus::Result<OwnerChangedStream<'static>> {
        self.proxy.receive_owner_changed().await
    }

    pub(crate) async fn owner(&self) -> String {
        let Ok(dbus) = DBusProxy::new(&self.bus).await else {
            return String::new();
        };
        let Ok(name) = BusName::try_from(NOTIFICATIONS) else {
            return String::new();
        };
        dbus.get_name_owner(name)
            .await
            .map(|owner| owner.to_string())
            .unwrap_or_default()
    }

    pub(crate) async fn show(&self, note: &LaptopNote) -> Option<u32> {
        let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
        hints.insert("resident", Value::Bool(true));
        if note.silent {
            hints.insert("urgency", Value::U8(LOW_URGENCY));
            hints.insert("suppress-sound", Value::Bool(true));
        } else {
            hints.insert("urgency", Value::U8(NORMAL_URGENCY));
        }
        if note.chat {
            hints.insert("category", Value::from(CHAT_CATEGORY));
        }
        if let Some(picture) = &note.picture {
            hints.insert("image-path", Value::from(picture.as_str()));
        }
        if let Some(error) = &note.reply_error {
            hints.insert(REPLY_ERROR_HINT, Value::from(error.as_str()));
        }
        let actions: Vec<&str> = note.actions.iter().map(String::as_str).collect();
        let body = (
            APP_NAME,
            note.replaces,
            ICON,
            note.summary.as_str(),
            note.body.as_str(),
            actions,
            hints,
            NO_EXPIRY_OF_OURS,
        );
        let call = self.proxy.call_with_flags::<_, _, u32>(
            "Notify",
            MethodFlags::NoAutoStart.into(),
            &body,
        );
        let Ok(answer) = time::timeout(ANSWER_WAIT, call).await else {
            log::warn!("the desktop's notifications don't answer");
            return None;
        };
        answer
            .inspect_err(|error| log::debug!("a device's notification was not shown: {error}"))
            .ok()
            .flatten()
    }

    pub(crate) async fn close(&self, id: u32) {
        let body = (id,);
        let call = self.proxy.call_with_flags::<_, _, ()>(
            "CloseNotification",
            MethodFlags::NoAutoStart.into(),
            &body,
        );
        time::timeout(ANSWER_WAIT, call).await.ok();
    }
}
