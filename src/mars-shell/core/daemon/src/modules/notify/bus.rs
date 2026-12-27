use std::collections::HashMap;

use tokio::sync::{mpsc, oneshot};
use zbus::fdo::{DBusProxy, NameLostStream, RequestNameFlags};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Value};

use super::note::{Call, Hint, Image, NoteError};

const PATH: &str = "/org/freedesktop/Notifications";
const LIVE_NAME: &str = "org.freedesktop.Notifications";
const DEV_NAME: &str = "org.mars.DevNotifications";
const IMAGE_DATA_SIGNATURE: &str = "(iiibiiay)";
const RESTARTING: &str = "restarting";
const SERVER_NAME: &str = "mars-shell";
const VENDOR: &str = "marsian";
const VERSION: &str = "1";
const SPEC_VERSION: &str = "1.2";
const CAPABILITIES: [&str; 7] = [
    "actions",
    "inline-reply",
    "body",
    "body-markup",
    "body-hyperlinks",
    "icon-static",
    "persistence",
];

pub(super) enum Request {
    Notify(Call, oneshot::Sender<Result<u32, NoteError>>),
    Close(u32),
}

struct Server {
    tx: mpsc::UnboundedSender<Request>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[expect(
        clippy::too_many_arguments,
        reason = "the Notify method's arguments, as the specification has them"
    )]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> zbus::fdo::Result<u32> {
        let hints = hints.into_iter().map(|(k, v)| (k, hint(&v))).collect();
        let call = Call {
            app_name,
            replaces_id,
            app_icon,
            summary,
            body,
            actions,
            hints,
            timeout: expire_timeout,
        };
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(Request::Notify(call, reply))
            .map_err(|_| zbus::fdo::Error::Failed(RESTARTING.into()))?;
        match answer.await {
            Ok(Ok(id)) => Ok(id),
            Ok(Err(malformed)) => Err(zbus::fdo::Error::Failed(malformed.to_string())),
            Err(_) => Err(zbus::fdo::Error::Failed(RESTARTING.into())),
        }
    }

    fn close_notification(&self, id: u32) {
        if self.tx.send(Request::Close(id)).is_err() {
            log::debug!("notify: CloseNotification {id} while the module restarts");
        }
    }

    #[expect(clippy::unused_self, reason = "a D-Bus method needs its object")]
    fn get_capabilities(&self) -> Vec<String> {
        CAPABILITIES.map(String::from).to_vec()
    }

    #[expect(clippy::unused_self, reason = "a D-Bus method needs its object")]
    fn get_server_information(&self) -> (String, String, String, String) {
        (
            SERVER_NAME.into(),
            VENDOR.into(),
            VERSION.into(),
            SPEC_VERSION.into(),
        )
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn notification_replied(
        emitter: &SignalEmitter<'_>,
        id: u32,
        text: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn activation_token(
        emitter: &SignalEmitter<'_>,
        id: u32,
        activation_token: &str,
    ) -> zbus::Result<()>;
}

pub(super) struct Bus {
    pub conn: zbus::Connection,
    pub calls: mpsc::UnboundedReceiver<Request>,
    pub name: &'static str,
    pub name_lost: NameLostStream,
    pub owned: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Serving {
    TheDesktop,
    ItsOwnName,
}

pub(super) async fn start(serving: Serving) -> zbus::Result<Bus> {
    let (tx, calls) = mpsc::unbounded_channel();
    let conn = zbus::connection::Builder::session()?
        .serve_at(PATH, Server { tx })?
        .build()
        .await?;
    let (name, flags) = if serving == Serving::TheDesktop {
        (
            LIVE_NAME,
            RequestNameFlags::ReplaceExisting | RequestNameFlags::AllowReplacement,
        )
    } else {
        (DEV_NAME, RequestNameFlags::DoNotQueue.into())
    };
    let name_lost = DBusProxy::new(&conn).await?.receive_name_lost().await?;
    let reply = conn.request_name_with_flags(name, flags).await;
    let owned = matches!(
        reply,
        Ok(zbus::fdo::RequestNameReply::PrimaryOwner | zbus::fdo::RequestNameReply::AlreadyOwner)
    );
    if !owned {
        log::warn!("notify: {name} is someone else's: not serving it");
    }
    Ok(Bus {
        conn,
        calls,
        name,
        name_lost,
        owned,
    })
}

impl Bus {
    fn emitter(&self) -> Option<SignalEmitter<'_>> {
        SignalEmitter::new(&self.conn, PATH).ok()
    }

    pub(super) async fn closed(&self, id: u32, reason: u32) {
        if let Some(emitter) = self.emitter() {
            warn_unsent(Server::notification_closed(&emitter, id, reason).await);
        }
    }

    pub(super) async fn invoked(&self, id: u32, key: &str) {
        if let Some(emitter) = self.emitter() {
            warn_unsent(Server::action_invoked(&emitter, id, key).await);
        }
    }

    pub(super) async fn replied(&self, id: u32, text: &str) {
        if let Some(emitter) = self.emitter() {
            warn_unsent(Server::notification_replied(&emitter, id, text).await);
        }
    }

    pub(super) async fn token(&self, id: u32, token: &str) {
        if let Some(emitter) = self.emitter() {
            warn_unsent(Server::activation_token(&emitter, id, token).await);
        }
    }
}

fn warn_unsent(sent: zbus::Result<()>) {
    if let Err(error) = sent {
        log::warn!("notify: a signal: {error}");
    }
}

fn hint(value: &Value<'_>) -> Hint {
    match value {
        Value::Str(text) => Hint::Str(text.to_string()),
        Value::Bool(flag) => Hint::Bool(*flag),
        Value::U8(n) => Hint::Int(i64::from(*n)),
        Value::I16(n) => Hint::Int(i64::from(*n)),
        Value::U16(n) => Hint::Int(i64::from(*n)),
        Value::I32(n) => Hint::Int(i64::from(*n)),
        Value::U32(n) => Hint::Int(i64::from(*n)),
        Value::I64(n) => Hint::Int(*n),
        Value::U64(n) => i64::try_from(*n).map_or(Hint::Other, Hint::Int),
        Value::F64(f) => Hint::Int(truncated(*f)),
        Value::Value(inner) => hint(inner),
        Value::Structure(fields) if value.value_signature().to_string() == IMAGE_DATA_SIGNATURE => {
            image(fields.fields()).map_or(Hint::Other, Hint::Image)
        }
        _ => Hint::Other,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Python's int() of a double: toward zero, saturating where the double is out of range"
)]
fn truncated(f: f64) -> i64 {
    f.trunc() as i64
}

fn image(fields: &[Value<'_>]) -> Option<Image> {
    let int = |index: usize| match fields.get(index) {
        Some(Value::I32(n)) => Some(*n),
        _ => None,
    };
    let Some(Value::Bool(alpha)) = fields.get(3) else {
        return None;
    };
    let Some(Value::Array(bytes)) = fields.get(6) else {
        return None;
    };
    let data = bytes
        .iter()
        .map(|byte| match byte {
            Value::U8(byte) => Some(*byte),
            _ => None,
        })
        .collect::<Option<Vec<u8>>>()?;
    Some(Image {
        width: int(0)?,
        height: int(1)?,
        rowstride: int(2)?,
        alpha: *alpha,
        bits: int(4)?,
        channels: int(5)?,
        data,
    })
}
