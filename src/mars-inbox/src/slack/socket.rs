use crate::lock::lock;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use log::{debug, info, warn};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};
use tokio_websockets::{ClientBuilder, Connector, Message as Frame};
use ureq::http::{HeaderName, HeaderValue, Uri};

use super::api::{Api, DEAD, encode};
use super::{Sl, availability, events, sync};
use crate::bus::State;

const PING_EVERY: Duration = Duration::from_secs(30);
const DEAD_AFTER: Duration = Duration::from_mins(2);

const FIRST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_WAIT: Duration = Duration::from_mins(5);

const QUICK_RECONNECT: Duration = Duration::from_mins(1);
const CONNECT_FOR: Duration = Duration::from_secs(30);

const RECONNECT_URL_EXPIRED: i64 = 1;

const PRIMARY: &str = "wss://wss-primary.slack.com/";
const START_ARGS: &str = "?agent=client&org_wide_aware=true&agent_version=1695088041&eac_cache_ts=true&cache_ts=0\
    &name_tagging=true&only_self_subteams=true&connect_only=true&ms_latest=true";

static TLS: LazyLock<Connector> = LazyLock::new(|| {
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    Connector::Rustls(TlsConnector::from(Arc::new(
        ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )))
});

pub(super) fn with_params(base: &str, token: &str, gateway: &str) -> String {
    let params = [
        ("token", token),
        ("sync_desync", "1"),
        ("slack_client", "desktop"),
        ("start_args", START_ARGS),
        ("no_query_on_subscribe", "1"),
        ("flannel", "3"),
        ("lazy_channels", "1"),
        ("gateway_server", gateway),
        ("batch_presence_aware", "1"),
    ];
    let query: Vec<String> = params
        .iter()
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect();
    let joiner = if base.contains('?') { '&' } else { '?' };
    format!("{base}{joiner}{}", query.join("&"))
}

async fn address(sl: &Sl, api: &Api) -> String {
    if let Some(url) = lock(&sl.reconnect_url).take() {
        return url;
    }
    let gateway = format!("{}-1", api.team);
    let text = |v: &Value, key: &str| {
        v.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    match api.call("client.getWebSocketURL", &[]).await {
        Ok(answer) => {
            if let Some(url) =
                text(&answer, "primary_websocket_url").or_else(|| text(&answer, "url"))
            {
                let gateway = text(&answer, "routing_context").unwrap_or(gateway);
                return with_params(&url, &api.token, &gateway);
            }
        }
        Err(e) => debug!("client.getWebSocketURL: {e:#}"),
    }
    match api.call("rtm.connect", &[]).await {
        Ok(answer) => {
            if let Some(url) = text(&answer, "url") {
                return with_params(&url, &api.token, &gateway);
            }
        }
        Err(e) => debug!("rtm.connect: {e:#}"),
    }
    with_params(PRIMARY, &api.token, &gateway)
}

type Socket =
    tokio_websockets::WebSocketStream<tokio_websockets::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(url: &str, api: &Api) -> Result<Socket> {
    let uri: Uri = url
        .parse()
        .map_err(|e| anyhow!("the socket's address: {e}"))?;
    let header = |value: &str| HeaderValue::from_str(value).map_err(|e| anyhow!("{e}"));
    let builder = ClientBuilder::from_uri(uri)
        .connector(&TLS)
        .add_header(
            HeaderName::from_static("origin"),
            HeaderValue::from_static("https://app.slack.com"),
        )?
        .add_header(
            HeaderName::from_static("cookie"),
            header(&format!("d={}", api.d))?,
        )?
        .add_header(HeaderName::from_static("user-agent"), header(&api.ua)?)?;
    let (socket, _) = tokio::time::timeout(CONNECT_FOR, builder.connect())
        .await
        .map_err(|_| anyhow!("Slack's socket didn't answer"))??;
    Ok(socket)
}

pub(super) async fn run(sl: &Arc<Sl>) {
    let Ok(api) = sl.api() else { return };
    let mut wait = FIRST_WAIT;
    let mut first = true;
    let mut down_since: Option<Instant> = None;
    loop {
        if api.is_dead() {
            return;
        }
        let url = address(sl, &api).await;
        if api.is_dead() {
            return;
        }
        match connect(&url, &api).await {
            Ok(socket) => {
                let mut hello = false;
                let connection = Connection {
                    sl,
                    api: &api,
                    first,
                    down_since,
                };
                let ended = connection.serve(socket, &mut hello).await;
                if hello {
                    wait = FIRST_WAIT;
                    first = false;
                }
                down_since = match ended {
                    Ok(()) => Some(Instant::now()),
                    Err(e) => {
                        warn!("Slack's socket: {e:#}");
                        None
                    }
                };
            }
            Err(e) => warn!("connecting to Slack's socket: {e:#}"),
        }
        *lock(&sl.outbox) = None;
        if api.is_dead() {
            return;
        }
        sl.set_state(State::Connecting, "").await;
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = api.died.notified() => return,
        }
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

struct Connection<'a> {
    sl: &'a Arc<Sl>,
    api: &'a Api,
    first: bool,
    down_since: Option<Instant>,
}

enum Reaction {
    Carry,
    Pong,
    End,
}

impl Connection<'_> {
    async fn serve(&self, socket: Socket, hello: &mut bool) -> Result<()> {
        let (tx, mut outgoing) = mpsc::unbounded_channel::<String>();
        *lock(&self.sl.outbox) = Some(tx);
        let (mut sink, mut stream) = socket.split();
        let mut ping = tokio::time::interval(PING_EVERY);
        ping.tick().await;
        let mut last_heard = Instant::now();
        loop {
            tokio::select! {
                next = tokio::time::timeout_at((last_heard + DEAD_AFTER).into(), stream.next()) => {
                    let Ok(next) = next else { bail!("nothing from Slack for {} s", DEAD_AFTER.as_secs()) };
                    let Some(frame) = next else { return Ok(()) };
                    let frame = frame?;
                    last_heard = Instant::now();
                    if frame.is_close() {
                        return Ok(());
                    }
                    let Some(text) = frame.as_text() else { continue };
                    let Ok(event) = serde_json::from_str::<Value>(text) else { continue };
                    match self.react(&event, hello).await {
                        Reaction::Carry => {}
                        Reaction::Pong => {
                            sink.send(Frame::text(json!({"type": "pong"}).to_string())).await?;
                        }
                        Reaction::End => return Ok(()),
                    }
                }
                _ = ping.tick() => {
                    let id = self.sl.next_id();
                    sink.send(Frame::text(json!({"type": "ping", "id": id}).to_string())).await?;
                }
                Some(text) = outgoing.recv() => {
                    sink.send(Frame::text(text)).await?;
                }
                () = self.api.died.notified() => return Ok(()),
            }
        }
    }

    async fn react(&self, event: &Value, hello: &mut bool) -> Reaction {
        match event
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "hello" => {
                *hello = true;
                self.said_hello(event).await;
                Reaction::Carry
            }
            "goodbye" => {
                info!("Slack said goodbye; connecting again");
                Reaction::End
            }
            "reconnect_url" => {
                if let Some(url) = event.get("url").and_then(Value::as_str) {
                    *lock(&self.sl.reconnect_url) = Some(url.to_string());
                }
                Reaction::Carry
            }
            "error" => self.said_error(event),
            "ping" => Reaction::Pong,
            "pong" => Reaction::Carry,
            _ => {
                events::on_event(self.sl, event).await;
                Reaction::Carry
            }
        }
    }

    async fn said_hello(&self, event: &Value) {
        info!("connected to Slack");
        self.sl.set_state(State::Connected, "").await;
        availability::connected(self.sl);
        let quick = event.get("fast_reconnect").and_then(Value::as_bool) == Some(true)
            && self
                .down_since
                .is_some_and(|at| at.elapsed() < QUICK_RECONNECT);
        if !self.first && !quick {
            let sl = Arc::clone(self.sl);
            tokio::spawn(async move {
                if let Err(e) = sync::catch_up(&sl).await {
                    warn!("catching up: {e:#}");
                }
            });
        }
    }

    fn said_error(&self, event: &Value) -> Reaction {
        let code = event
            .pointer("/error/code")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let said = event
            .pointer("/error/msg")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if code == RECONNECT_URL_EXPIRED {
            lock(&self.sl.reconnect_url).take();
            return Reaction::End;
        }
        if DEAD.iter().any(|dead| said.contains(dead)) {
            self.api.die(&said);
            return Reaction::End;
        }
        warn!("Slack's socket said: {code} {said}");
        Reaction::Carry
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_carries_the_web_clients_parameters() {
        let url = with_params("wss://wss-primary.slack.com/", "xoxc-1-2", "T1-1");
        assert!(url.starts_with("wss://wss-primary.slack.com/?token=xoxc-1-2&sync_desync=1&slack_client=desktop&start_args=%3Fagent%3Dclient%26"));
        assert!(url.ends_with("&no_query_on_subscribe=1&flannel=3&lazy_channels=1&gateway_server=T1-1&batch_presence_aware=1"));
        assert!(url.parse::<Uri>().is_ok());
        let given = with_params(
            "wss://wss-primary.slack.com/websocket/abc?ticket=1",
            "xoxc-1",
            "T1-1",
        );
        assert!(
            given.starts_with("wss://wss-primary.slack.com/websocket/abc?ticket=1&token=xoxc-1&")
        );
    }
}
