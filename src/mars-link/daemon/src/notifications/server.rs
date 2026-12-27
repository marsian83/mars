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
use crate::desktop_notice::OWN_HINT;

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
const NO_EXPIRY_OF_OURS: i32 = -1;
const ANSWER_WAIT: Duration = Duration::from_secs(5);
const LOW_URGENCY: u8 = 0;
const NORMAL_URGENCY: u8 = 1;
const CHAT_CATEGORY: &str = "im.received";
const APP_KEY_HINT: &str = "x-mars-app-key";
const APP_NAME_HINT: &str = "x-mars-app-name";
const KEY_PREFIX: &str = "link/";
const REPLY_ERROR_HINT: &str = "x-mars-reply-error";
const NO_TOAST_HINT: &str = "x-mars-no-toast";
const POSTED_MS_HINT: &str = "x-mars-posted-ms";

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
        let actions: Vec<&str> = note.actions.iter().map(String::as_str).collect();
        let body = (
            APP_NAME,
            note.replaces,
            ICON,
            note.summary.as_str(),
            note.body.as_str(),
            actions,
            hints(note),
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
        let unanswered = MethodFlags::NoAutoStart | MethodFlags::NoReplyExpected;
        self.proxy
            .call_with_flags::<_, _, ()>("CloseNotification", unanswered, &body)
            .await
            .ok();
    }
}

fn hints(note: &LaptopNote) -> HashMap<&'static str, Value<'_>> {
    let mut hints = match &note.app {
        Some(app) => {
            let key = Value::from(format!("{KEY_PREFIX}{}", app.package));
            HashMap::from([
                (APP_KEY_HINT, key),
                (APP_NAME_HINT, Value::from(app.name.as_str())),
            ])
        }
        None => HashMap::from([(OWN_HINT, Value::Bool(true))]),
    };
    hints.insert("resident", Value::Bool(true));
    if note.silent {
        hints.insert("urgency", Value::U8(LOW_URGENCY));
        hints.insert("suppress-sound", Value::Bool(true));
    } else {
        hints.insert("urgency", Value::U8(NORMAL_URGENCY));
    }
    if note.posted > 0 {
        hints.insert(POSTED_MS_HINT, Value::U64(note.posted));
    }
    if note.chat {
        hints.insert("category", Value::from(CHAT_CATEGORY));
    }
    if let Some(picture) = &note.picture {
        hints.insert("image-path", Value::from(picture.as_str()));
    }
    if let Some(error) = &note.reply_error {
        hints.insert(REPLY_ERROR_HINT, Value::from(error.as_str()));
    } else if note.silent {
        hints.insert(NO_TOAST_HINT, Value::Bool(true));
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::super::note::App;
    use super::*;

    #[test]
    fn a_silent_note_asks_for_no_toast_unless_its_reply_failed() {
        let mut note = LaptopNote::plain("Alice".to_owned(), "hi");
        assert!(!hints(&note).contains_key(NO_TOAST_HINT));
        note.silent = true;
        assert_eq!(hints(&note)[NO_TOAST_HINT], Value::Bool(true));
        note.reply_error = Some("The app didn't take the reply".to_owned());
        assert!(!hints(&note).contains_key(NO_TOAST_HINT));
        assert!(hints(&note).contains_key(REPLY_ERROR_HINT));
    }

    #[test]
    fn a_devices_app_is_named_by_its_package_and_our_own_notice_by_none() {
        let mut note = LaptopNote::plain("Alice".to_owned(), "hi");
        assert_eq!(hints(&note)[OWN_HINT], Value::Bool(true));
        note.app = Some(App {
            package: "org.example.chat".to_owned(),
            name: "Chat".to_owned(),
        });
        let hints = hints(&note);
        assert_eq!(hints[APP_KEY_HINT], Value::from("link/org.example.chat"));
        assert_eq!(hints[APP_NAME_HINT], Value::from("Chat"));
        assert!(!hints.contains_key(OWN_HINT));
    }

    #[test]
    fn a_note_tells_when_the_device_posted_it_if_it_said() {
        let mut note = LaptopNote::plain("Alice".to_owned(), "hi");
        assert!(!hints(&note).contains_key(POSTED_MS_HINT));
        note.posted = 1_797_859_827_040;
        assert_eq!(hints(&note)[POSTED_MS_HINT], Value::U64(note.posted));
    }
}
