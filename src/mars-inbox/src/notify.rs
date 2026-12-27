use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use futures_util::StreamExt;
use tokio::sync::OnceCell;
use zbus::Connection;
use zbus::zvariant::Value;

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    #[expect(
        clippy::too_many_arguments,
        reason = "a D-Bus method's arguments are its wire signature"
    )]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;

    fn close_notification(&self, id: u32) -> zbus::Result<()>;

    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;

    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action_key: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    fn notification_replied(&self, id: u32, text: String) -> zbus::Result<()>;
}

pub(crate) const INLINE_REPLY: &str = "inline-reply";
const APP_KEY_HINT: &str = "x-mars-app-key";
const REPLY_ERROR_HINT: &str = "x-mars-reply-error";

static PROXY: OnceCell<NotificationsProxy<'static>> = OnceCell::const_new();

async fn proxy() -> Result<&'static NotificationsProxy<'static>> {
    Ok(PROXY
        .get_or_try_init(|| async {
            let bus = Connection::session().await?;
            NotificationsProxy::new(&bus).await
        })
        .await?)
}

#[derive(Default)]
pub(crate) struct Notification<'a> {
    pub app: &'a str,
    pub icon: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub image: Option<&'a Path>,
    pub actions: &'a [(&'a str, &'a str)],
    pub replaces: u32,
    pub critical: bool,
    pub silent: bool,
    pub category: &'a str,
    pub reply_error: Option<&'a str>,
}

pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(crate) async fn send(n: Notification<'_>) -> Result<u32> {
    let app_key = format!("inbox/{}", n.app.to_lowercase());
    let mut hints: HashMap<&str, Value> = HashMap::from([(APP_KEY_HINT, Value::from(app_key))]);
    if !n.category.is_empty() {
        hints.insert("category", Value::from(n.category));
    }
    if n.critical {
        hints.insert("urgency", Value::from(2u8));
    }
    if n.silent {
        hints.insert("suppress-sound", Value::from(true));
    }
    if let Some(path) = n.image.and_then(Path::to_str) {
        hints.insert("image-path", Value::from(path));
    }
    if let Some(error) = n.reply_error {
        hints.insert(REPLY_ERROR_HINT, Value::from(error));
    }
    let actions: Vec<&str> = n
        .actions
        .iter()
        .flat_map(|(key, label)| [*key, *label])
        .collect();
    let id = proxy()
        .await?
        .notify(
            n.app,
            n.replaces,
            n.icon,
            n.title,
            &escape(n.body),
            &actions,
            hints,
            -1,
        )
        .await?;
    Ok(id)
}

pub(crate) async fn replies_inline() -> bool {
    match proxy().await {
        Ok(proxy) => proxy
            .get_capabilities()
            .await
            .is_ok_and(|can| can.iter().any(|c| c == INLINE_REPLY)),
        Err(_) => false,
    }
}

pub(crate) async fn close(id: u32) {
    if let Ok(proxy) = proxy().await {
        proxy.close_notification(id).await.ok();
    }
}

pub(crate) enum Outcome {
    Action(u32, String),
    Replied(u32, String),
    Closed(u32),
    ServerChanged,
}

fn outcome(signal: zbus::Message) -> Option<Outcome> {
    if let Some(pressed) = ActionInvoked::from_message(signal.clone()) {
        let args = pressed.args().ok()?;
        return Some(Outcome::Action(args.id, args.action_key));
    }
    if let Some(replied) = NotificationReplied::from_message(signal.clone()) {
        let args = replied.args().ok()?;
        return Some(Outcome::Replied(args.id, args.text));
    }
    let closed = NotificationClosed::from_message(signal)?;
    Some(Outcome::Closed(closed.args().ok()?.id))
}

pub(crate) async fn watch<F, Fut>(on: F) -> Result<()>
where
    F: Fn(Outcome) -> Fut,
    Fut: Future<Output = ()>,
{
    let proxy = proxy().await?.inner();
    let mut signals = proxy.receive_all_signals().await?;
    let mut owners = proxy.receive_owner_changed().await?;
    loop {
        let outcome = tokio::select! {
            Some(signal) = signals.next() => outcome(signal),
            Some(_) = owners.next() => Some(Outcome::ServerChanged),
            else => return Ok(()),
        };
        if let Some(outcome) = outcome {
            on(outcome).await;
        }
    }
}
