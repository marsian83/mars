//! A screen (or a window) to share in a call, chosen the desktop's way: the ScreenCast
//! portal asks (on Hyprland its share picker) and hands back a PipeWire stream of it, which
//! a GStreamer pipeline reads (`pipewiresrc path=<node>`). The stream lasts as long as the
//! portal session does: as long as this `Screen` lives (dropped, its connection goes, and
//! the portal ends the session with it).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::{Result, anyhow, bail};
use futures_util::StreamExt;
use zbus::Connection;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const DESKTOP: &str = "/org/freedesktop/portal/desktop";
const SCREENCAST: &str = "org.freedesktop.portal.ScreenCast";
/// Source types: a monitor, a window.
const MONITOR_OR_WINDOW: u32 = 1 | 2;
/// The pointer drawn into the picture.
const CURSOR_EMBEDDED: u32 = 2;

pub struct Screen {
    /// The PipeWire node the picture comes from.
    pub node: u32,
    session: OwnedObjectPath,
    connection: Connection,
}

static TOKENS: AtomicU32 = AtomicU32::new(0);

fn token() -> String {
    format!(
        "mars_inbox_{}_{}",
        std::process::id(),
        TOKENS.fetch_add(1, Ordering::Relaxed)
    )
}

impl Screen {
    /// Asks which screen or window to share. Ok(None): the asking was put away (nothing chosen).
    pub async fn pick() -> Result<Option<Screen>> {
        let connection = Connection::session().await?;
        let cast = zbus::Proxy::new(&connection, PORTAL, DESKTOP, SCREENCAST).await?;

        let (handle, session_token) = (token(), token());
        let asked = (options(&[
            ("handle_token", Value::from(handle.as_str())),
            ("session_handle_token", Value::from(session_token.as_str())),
        ]),);
        let Some(made) = request(&connection, &cast, "CreateSession", &handle, &asked).await?
        else {
            return Ok(None);
        };
        let session: String = made
            .get("session_handle")
            .and_then(|v| String::try_from(v.try_clone().ok()?).ok())
            .ok_or_else(|| anyhow!("the portal gave no session"))?;
        let session = OwnedObjectPath::try_from(session)?;

        let cursor = cursor_mode(&cast).await;
        let handle = token();
        let mut wanted = vec![
            ("handle_token", Value::from(handle.as_str())),
            ("types", Value::from(MONITOR_OR_WINDOW)),
            ("multiple", Value::from(false)),
        ];
        if let Some(cursor) = cursor {
            wanted.push(("cursor_mode", Value::from(cursor)));
        }
        let asked = (ObjectPath::from(&session), options(&wanted));
        let selected = request(&connection, &cast, "SelectSources", &handle, &asked).await?;
        let mut screen = Screen {
            node: 0,
            session: session.clone(),
            connection: connection.clone(),
        };
        if selected.is_none() {
            return Ok(None);
        }
        let handle = token();
        let asked = (
            ObjectPath::from(&session),
            "",
            options(&[("handle_token", Value::from(handle.as_str()))]),
        );
        let Some(started) = request(&connection, &cast, "Start", &handle, &asked).await? else {
            return Ok(None);
        };
        let streams = started
            .get("streams")
            .ok_or_else(|| anyhow!("the portal gave no stream"))?;
        let streams = <Vec<(u32, HashMap<String, OwnedValue>)>>::try_from(streams.try_clone()?)?;
        let Some((node, _)) = streams.into_iter().next() else {
            bail!("the portal gave no stream")
        };
        screen.node = node;
        Ok(Some(screen))
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let (connection, session) = (self.connection.clone(), self.session.clone());
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                if let Ok(it) = zbus::Proxy::new(
                    &connection,
                    PORTAL,
                    session.as_str(),
                    "org.freedesktop.portal.Session",
                )
                .await
                {
                    let _ = it.call_method("Close", &()).await;
                }
            });
        }
    }
}

fn options<'a>(pairs: &[(&'a str, Value<'a>)]) -> HashMap<&'a str, Value<'a>> {
    pairs
        .iter()
        .map(|(k, v)| (*k, v.try_clone().expect("plain values")))
        .collect()
}

/// Embedded, where the portal can draw the pointer in.
async fn cursor_mode(cast: &zbus::Proxy<'_>) -> Option<u32> {
    let modes: u32 = cast.get_property("AvailableCursorModes").await.ok()?;
    (modes & CURSOR_EMBEDDED != 0).then_some(CURSOR_EMBEDDED)
}

/// One of the portal's asks: the call, then its answer (a Response signal on a request
/// object of its own, listened for before asking). Ok(None): put away, nothing chosen.
async fn request<B>(
    connection: &Connection,
    cast: &zbus::Proxy<'_>,
    method: &str,
    handle: &str,
    body: &B,
) -> Result<Option<HashMap<String, OwnedValue>>>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let sender = connection
        .unique_name()
        .ok_or_else(|| anyhow!("no bus name"))?;
    let sender = sender.trim_start_matches(':').replace('.', "_");
    let path = format!("{DESKTOP}/request/{sender}/{handle}");
    let answer = zbus::Proxy::new(
        connection,
        PORTAL,
        path.as_str(),
        "org.freedesktop.portal.Request",
    )
    .await?;
    let mut responses = answer.receive_signal("Response").await?;
    cast.call_method(method, body).await?;
    let response = responses
        .next()
        .await
        .ok_or_else(|| anyhow!("the portal went away"))?;
    let (code, results): (u32, HashMap<String, OwnedValue>) = response.body().deserialize()?;
    match code {
        0 => Ok(Some(results)),
        1 => Ok(None),
        _ => bail!("the portal couldn't share the screen ({method})"),
    }
}
