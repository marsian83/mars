use std::collections::HashMap;
use std::ffi::OsString;
use std::sync::Arc;
use std::sync::Mutex;

use futures_lite::StreamExt;
use mars_link_core::lock;
use zbus::Connection;
use zbus::Proxy;
use zbus::proxy::CacheProperties;
use zbus::proxy::MethodFlags;
use zbus::zvariant::Value;

const NOTIFICATIONS: &str = "org.freedesktop.Notifications";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
pub(crate) const APP_NAME: &str = "Phones and tablets";
pub(crate) const ICON: &str = "phone-symbolic";
pub(crate) const OWN_HINT: &str = "x-mars-own";
const OPEN_ACTION: &str = "default";
const OPEN_LABEL: &str = "Open";
const SERVER_TIMEOUT: i32 = -1;
const LOW_URGENCY: u8 = 0;
const OPENER: &str = "xdg-open";

pub(crate) struct Note<'a> {
    pub(crate) replaces: Option<u32>,
    pub(crate) summary: &'a str,
    pub(crate) body: &'a str,
    pub(crate) progress: Option<u8>,
    pub(crate) opens: Option<OsString>,
}

impl<'a> Note<'a> {
    pub(crate) fn plain(summary: &'a str, body: &'a str) -> Self {
        Self {
            replaces: None,
            summary,
            body,
            progress: None,
            opens: None,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Notifier {
    proxy: Option<Proxy<'static>>,
    opens: Arc<Mutex<HashMap<u32, OsString>>>,
}

impl Notifier {
    pub(crate) async fn new(bus: &Connection) -> Self {
        let proxy = notifications(bus)
            .await
            .inspect_err(|error| log::warn!("no desktop notifications: {error}"))
            .ok();
        let notifier = Self {
            proxy,
            opens: Arc::default(),
        };
        if let Some(proxy) = notifier.proxy.clone() {
            tokio::spawn(follow_actions(proxy, Arc::clone(&notifier.opens)));
        }
        notifier
    }

    pub(crate) async fn show(&self, note: Note<'_>) -> Option<u32> {
        let proxy = self.proxy.as_ref()?;
        let actions: Vec<&str> = if note.opens.is_some() {
            vec![OPEN_ACTION, OPEN_LABEL]
        } else {
            Vec::new()
        };
        let mut hints: HashMap<&str, Value<'_>> = HashMap::from([(OWN_HINT, Value::Bool(true))]);
        if let Some(percent) = note.progress {
            hints.insert("value", Value::I32(i32::from(percent)));
            hints.insert("suppress-sound", Value::Bool(true));
            hints.insert("urgency", Value::U8(LOW_URGENCY));
        }
        let body = (
            APP_NAME,
            note.replaces.unwrap_or_default(),
            ICON,
            note.summary,
            escaped(note.body),
            actions,
            hints,
            SERVER_TIMEOUT,
        );
        let id = proxy
            .call_with_flags::<_, _, u32>("Notify", MethodFlags::NoAutoStart.into(), &body)
            .await
            .inspect_err(|error| log::debug!("a notification was not shown: {error}"))
            .ok()
            .flatten()?;
        let mut opens = lock(&self.opens);
        if let Some(replaced) = note.replaces {
            opens.remove(&replaced);
        }
        if let Some(target) = note.opens {
            opens.insert(id, target);
        }
        Some(id)
    }

    pub(crate) async fn close(&self, id: u32) {
        if let Some(proxy) = &self.proxy {
            proxy
                .call_with_flags::<_, _, ()>(
                    "CloseNotification",
                    MethodFlags::NoAutoStart.into(),
                    &(id,),
                )
                .await
                .ok();
        }
    }
}

pub(crate) fn open(target: OsString) {
    tokio::spawn(async move {
        let opened = tokio::process::Command::new(OPENER)
            .arg(&target)
            .kill_on_drop(false)
            .status()
            .await;
        if let Err(error) = opened {
            log::warn!("couldn't start {OPENER}: {error}");
        }
    });
}

fn escaped(body: &str) -> String {
    body.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

async fn notifications(bus: &Connection) -> zbus::Result<Proxy<'static>> {
    zbus::proxy::Builder::new(bus)
        .destination(NOTIFICATIONS)?
        .path(NOTIFICATIONS_PATH)?
        .interface(NOTIFICATIONS)?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

async fn follow_actions(proxy: Proxy<'static>, opens: Arc<Mutex<HashMap<u32, OsString>>>) {
    let (Ok(mut invoked), Ok(mut closed)) = (
        proxy.receive_signal("ActionInvoked").await,
        proxy.receive_signal("NotificationClosed").await,
    ) else {
        return;
    };
    loop {
        tokio::select! {
            Some(message) = invoked.next() => {
                let Ok((id, action)) = message.body().deserialize::<(u32, String)>() else {
                    continue;
                };
                let target = lock(&opens).get(&id).cloned();
                if let Some(target) = target.filter(|_| action == OPEN_ACTION) {
                    open(target);
                }
            }
            Some(message) = closed.next() => {
                if let Ok((id, _)) = message.body().deserialize::<(u32, u32)>() {
                    lock(&opens).remove(&id);
                }
            }
            else => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_shows_as_the_text_it_is() {
        assert_eq!(
            escaped("https://bank.example<b></b>@evil.example/?a=1&b=2"),
            "https://bank.example&lt;b&gt;&lt;/b&gt;@evil.example/?a=1&amp;b=2"
        );
    }
}
