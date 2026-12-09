//! Desktop notifications, straight to the notification daemon on the session bus.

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
    #[allow(clippy::too_many_arguments)]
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

/// The action that asks the server for a text field instead of a button press; the text
/// comes back as NotificationReplied.
pub const INLINE_REPLY: &str = "inline-reply";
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
pub struct Notification<'a> {
    /// The service, shown as the app: "WhatsApp".
    pub app: &'a str,
    pub icon: &'a str,
    pub title: &'a str,
    /// Plain text; escaped here, since the daemon reads the body as markup.
    pub body: &'a str,
    /// The sender's picture, when we have one.
    pub image: Option<&'a Path>,
    /// (key, label) pairs; the key "default" is what a click on it does.
    pub actions: &'a [(&'a str, &'a str)],
    /// The notification this one takes the place of (0 for none).
    pub replaces: u32,
    /// Needs you now and stays until dismissed (a call, being signed out).
    pub critical: bool,
    /// "im.received", "call.incoming", ...
    pub category: &'a str,
    /// Why the reply typed into this notification didn't go (it shows on it, the text kept).
    pub reply_error: Option<&'a str>,
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Shows it and returns the id the daemon gave it.
pub async fn send(n: Notification<'_>) -> Result<u32> {
    let mut hints: HashMap<&str, Value> = HashMap::new();
    if !n.category.is_empty() {
        hints.insert("category", Value::from(n.category));
    }
    if n.critical {
        hints.insert("urgency", Value::from(2u8));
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

/// Whether the server takes a reply typed into a notification (asked each time: the shell
/// that serves notifications can change).
pub async fn replies_inline() -> bool {
    match proxy().await {
        Ok(proxy) => proxy
            .get_capabilities()
            .await
            .is_ok_and(|can| can.iter().any(|c| c == INLINE_REPLY)),
        Err(_) => false,
    }
}

/// Takes one back (it was read elsewhere).
pub async fn close(id: u32) {
    if let Ok(proxy) = proxy().await {
        let _ = proxy.close_notification(id).await;
    }
}

pub enum Outcome {
    Action(u32, String),
    /// Text typed into the notification's reply field.
    Replied(u32, String),
    Closed(u32),
    /// Another daemon serves notifications now (or none): the ids the last one gave mean nothing.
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

/// Runs until the bus goes away, handing each button press, each close and each change of
/// daemon to `on`. Presses and closes come in the order the daemon sent them: a pressed
/// button closes its notification right after, and the press must be seen while its
/// notification is still known.
pub async fn watch<F, Fut>(on: F) -> Result<()>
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
