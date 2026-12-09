//! The live socket, as the web client opens it: its address from `client.getWebSocketURL`
//! (else `rtm.connect`, else Slack's primary gateway), with the web client's parameters,
//! Origin app.slack.com and the `d` cookie. A ping every 30 s; nothing heard for 120 s is a
//! dead connection. Slack's `reconnect_url` is used for the next connect; `goodbye` and
//! errors reconnect after 2 s, doubling to 5 minutes. A reconnect that wasn't quick (Slack's
//! `fast_reconnect`, or more than a minute down) catches up on what moved. After `hello`,
//! `presence_sub` names whom the shell watches (nobody until it does).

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

use super::api::{Api, encode};
use super::{Sl, availability, events, sync};
use crate::bus::State;

const PING_EVERY: Duration = Duration::from_secs(30);
const DEAD_AFTER: Duration = Duration::from_secs(120);
const FIRST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_WAIT: Duration = Duration::from_secs(300);
/// Down longer than this, a reconnect catches up even when Slack calls it quick.
const QUICK: Duration = Duration::from_secs(60);
const CONNECT_FOR: Duration = Duration::from_secs(30);
const PRIMARY: &str = "wss://wss-primary.slack.com/";
/// What the web client says of itself when it connects (as slaq sends it).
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

/// The socket's address with the web client's parameters.
pub fn with_params(base: &str, token: &str, gateway: &str) -> String {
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

/// Where to connect: the address Slack gave for reconnecting, else a fresh one.
async fn address(sl: &Sl, api: &Api) -> String {
    if let Some(url) = sl.reconnect_url.lock().unwrap().take() {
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

/// Keeps the socket up until the session dies.
pub async fn run(sl: &Arc<Sl>) {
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
                let ended = serve(sl, &api, socket, first, down_since, &mut hello).await;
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
        *sl.outbox.lock().unwrap() = None;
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

/// One connection, until it ends; `hello` turns true once Slack says hello on it.
async fn serve(
    sl: &Arc<Sl>,
    api: &Api,
    socket: Socket,
    first: bool,
    down_since: Option<Instant>,
    hello: &mut bool,
) -> Result<()> {
    let (tx, mut outgoing) = mpsc::unbounded_channel::<String>();
    *sl.outbox.lock().unwrap() = Some(tx);
    let (mut sink, mut stream) = socket.split();
    let mut ping = tokio::time::interval(PING_EVERY);
    ping.tick().await;
    let mut heard = Instant::now();
    loop {
        tokio::select! {
            next = tokio::time::timeout_at((heard + DEAD_AFTER).into(), stream.next()) => {
                let Ok(next) = next else { bail!("nothing from Slack for {} s", DEAD_AFTER.as_secs()) };
                let Some(frame) = next else { return Ok(()) };
                let frame = frame?;
                heard = Instant::now();
                if frame.is_close() {
                    return Ok(());
                }
                let Some(text) = frame.as_text() else { continue };
                let Ok(event) = serde_json::from_str::<Value>(text) else { continue };
                match event.get("type").and_then(Value::as_str).unwrap_or_default() {
                    "hello" => {
                        *hello = true;
                        info!("connected to Slack");
                        sl.set_state(State::Connected, "").await;
                        availability::connected(sl);
                        let quick = event.get("fast_reconnect").and_then(Value::as_bool) == Some(true)
                            && down_since.is_some_and(|at| at.elapsed() < QUICK);
                        if !first && !quick {
                            let sl = sl.clone();
                            tokio::spawn(async move {
                                if let Err(e) = sync::catch_up(&sl).await {
                                    warn!("catching up: {e:#}");
                                }
                            });
                        }
                    }
                    "goodbye" => {
                        info!("Slack said goodbye; connecting again");
                        return Ok(());
                    }
                    "reconnect_url" => {
                        if let Some(url) = event.get("url").and_then(Value::as_str) {
                            *sl.reconnect_url.lock().unwrap() = Some(url.to_string());
                        }
                    }
                    "error" => {
                        let code = event.pointer("/error/code").and_then(Value::as_i64).unwrap_or(0);
                        let said = event.pointer("/error/msg").and_then(Value::as_str).unwrap_or_default().to_string();
                        if code == 1 {
                            // (the address for reconnecting ran out)
                            sl.reconnect_url.lock().unwrap().take();
                            return Ok(());
                        }
                        if ["invalid_auth", "not_authed", "token_revoked", "account_inactive"].iter().any(|dead| said.contains(dead)) {
                            api.die(&said);
                            return Ok(());
                        }
                        warn!("Slack's socket said: {code} {said}");
                    }
                    "ping" => {
                        sink.send(Frame::text(json!({"type": "pong"}).to_string())).await?;
                    }
                    "pong" => {}
                    _ => events::on_event(sl, &event).await,
                }
            }
            _ = ping.tick() => {
                let id = sl.next_id();
                sink.send(Frame::text(json!({"type": "ping", "id": id}).to_string())).await?;
            }
            Some(text) = outgoing.recv() => {
                sink.send(Frame::text(text)).await?;
            }
            () = api.died.notified() => return Ok(()),
        }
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
