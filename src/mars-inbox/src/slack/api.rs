//! Slack's web API as the browser's own session calls it: `POST https://<workspace>/api/<method>`,
//! form-encoded with the page's token, and the `d` cookie exactly as Zen keeps it (no
//! `d-s`), under the Firefox user agent of the Zen that holds the session.
//!
//! Every request waits for the account's one limiter. A 429 (or Slack's `ratelimited`) is
//! waited out as told, never sooner. A dead session (`invalid_auth` and the like) stops all
//! traffic at once and says so (`died`); a web-client method Slack refuses this workspace is
//! not asked again this run.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use log::{debug, info, warn};
use serde_json::Value;
use tokio::sync::Notify;

/// Answers bigger than this aren't read (a large workspace's userBoot is a few MB).
const ANSWER_LIMIT: u64 = 64 << 20;
const TIMEOUT: Duration = Duration::from_secs(60);
/// How often a refused or rate-limited call is tried again, at most, after waiting as told.
const TRIES: usize = 3;
/// Slack's answers that mean the session is over.
const DEAD: [&str; 4] = [
    "invalid_auth",
    "not_authed",
    "token_revoked",
    "account_inactive",
];
/// Its answers that mean a web-client method isn't for this workspace (or this token).
const REFUSED: [&str; 4] = [
    "team_is_restricted",
    "not_allowed_token_type",
    "unknown_method",
    "enterprise_is_restricted",
];
/// The Firefox Zen 1.x was built on when its own isn't found.
const FIREFOX: u32 = 144;

/// Slack ended the session: nothing more is sent until it is replaced.
#[derive(Debug)]
pub struct Dead(pub String);

impl fmt::Display for Dead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Slack signed this session out ({})", self.0)
    }
}

impl std::error::Error for Dead {}

/// Slack answered `ok: false`.
#[derive(Debug)]
pub struct Failed {
    pub method: String,
    pub code: String,
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Slack refused {}: {}", self.method, self.code)
    }
}

impl std::error::Error for Failed {}

/// The web-client method isn't open to this workspace; it isn't asked again this run.
#[derive(Debug)]
pub struct Unavailable(pub String);

impl fmt::Display for Unavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "this workspace doesn't allow {}", self.0)
    }
}

impl std::error::Error for Unavailable {}

/// The error is Slack's `code` for that call.
pub fn is_code(e: &anyhow::Error, code: &str) -> bool {
    e.downcast_ref::<Failed>()
        .is_some_and(|failed| failed.code == code)
}

/// The methods only Slack's own clients call (and the old socket's `rtm.connect`, which
/// session tokens may not get): optional, and given up on when refused.
fn web_client_only(method: &str) -> bool {
    method.starts_with("client.")
        || method.starts_with("subscriptions.thread.")
        || method.starts_with("saved.")
        || matches!(
            method,
            "users.channelSections.list" | "blocks.actions" | "rtm.connect"
        )
}

/// The Firefox user agent of the Zen whose session this is, from its application.ini
/// (`[Gecko] MinVersion=144.0.2`).
pub fn user_agent(application_ini: &str) -> String {
    let mut in_gecko = false;
    let mut major = None;
    for line in application_ini.lines().map(str::trim) {
        if line.starts_with('[') {
            in_gecko = line == "[Gecko]";
        } else if in_gecko
            && let Some(version) = line
                .strip_prefix("MinVersion=")
                .or_else(|| line.strip_prefix("MaxVersion="))
        {
            major = major.or_else(|| {
                version
                    .split('.')
                    .next()
                    .and_then(|n| n.parse::<u32>().ok())
            });
        }
    }
    let major = major.unwrap_or(FIREFOX);
    format!("Mozilla/5.0 (X11; Linux x86_64; rv:{major}.0) Gecko/20100101 Firefox/{major}.0")
}

/// Text percent-encoded for a form or an address's query.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The account's requests over time: about one per 400 ms with bursts of four, history
/// and replies one per 1.2 s, Slack's slower methods one per 3 s, and nothing at all while
/// Slack said to wait.
#[derive(Debug)]
pub struct Bucket {
    tokens: f64,
    at: Instant,
    hold: Option<Instant>,
    last: HashMap<&'static str, Instant>,
}

const EVERY: Duration = Duration::from_millis(400);
const BURST: f64 = 4.0;

/// How far apart calls of a method keep (with the others of its kind): (kind, spacing).
fn spacing(method: &str) -> Option<(&'static str, Duration)> {
    let slow = Duration::from_secs(3);
    match method {
        "conversations.history" | "conversations.replies" => {
            Some(("history", Duration::from_millis(1200)))
        }
        "conversations.list" => Some(("conversations.list", slow)),
        "conversations.members" => Some(("conversations.members", slow)),
        "users.conversations" => Some(("users.conversations", slow)),
        "emoji.list" => Some(("emoji.list", slow)),
        "users.channelSections.list" => Some(("users.channelSections.list", slow)),
        "subscriptions.thread.getView" => Some(("subscriptions.thread.getView", slow)),
        "client.userBoot" => Some(("client.userBoot", slow)),
        "client.counts" => Some(("client.counts", slow)),
        "dnd.teamInfo" => Some(("dnd.teamInfo", slow)),
        _ => None,
    }
}

impl Bucket {
    pub fn new(now: Instant) -> Self {
        Self {
            tokens: BURST,
            at: now,
            hold: None,
            last: HashMap::new(),
        }
    }

    /// A call of `method` now: None if it may go (and it is counted), else how long to wait.
    pub fn take(&mut self, now: Instant, method: &str) -> Option<Duration> {
        if let Some(hold) = self.hold {
            if hold > now {
                return Some(hold - now);
            }
            self.hold = None;
        }
        let since = now.saturating_duration_since(self.at);
        self.tokens = (self.tokens + since.as_secs_f64() / EVERY.as_secs_f64()).min(BURST);
        self.at = now;
        let kind = spacing(method);
        if let Some((kind, gap)) = kind
            && let Some(last) = self.last.get(kind)
            && *last + gap > now
        {
            return Some(*last + gap - now);
        }
        if self.tokens < 1.0 {
            return Some(EVERY.mul_f64(1.0 - self.tokens));
        }
        self.tokens -= 1.0;
        if let Some((kind, _)) = kind {
            self.last.insert(kind, now);
        }
        None
    }

    /// Slack said to wait until `until`: nothing goes before.
    pub fn hold(&mut self, until: Instant) {
        self.hold = Some(self.hold.map_or(until, |hold| hold.max(until)));
    }
}

/// What came back from one request.
struct Answer {
    status: u16,
    retry_after: Option<u64>,
    body: String,
}

/// One workspace's session: whom requests go to, and as whom.
pub struct Api {
    /// "vectorshift.slack.com"
    pub host: String,
    pub team: String,
    pub token: String,
    /// The `d` cookie, as Zen stores it (percent-encoded).
    pub d: String,
    pub ua: String,
    agent: ureq::Agent,
    transfers: ureq::Agent,
    bucket: Mutex<Bucket>,
    refused: Mutex<HashSet<String>>,
    dead: AtomicBool,
    /// Told once when Slack ends the session.
    pub died: Notify,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

fn public_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .new_agent()
}

fn host_is_internal(url: &str) -> bool {
    use std::net::IpAddr;
    let Some(after) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = after.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = match authority.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or(authority),
    };
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => {
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_broadcast()
        }
        Ok(IpAddr::V6(ip)) => {
            let octets = ip.octets();
            ip.is_loopback()
                || ip.is_unspecified()
                || octets[0] & 0xfe == 0xfc
                || (octets[0] == 0xfe && octets[1] & 0xc0 == 0x80)
        }
        Err(_) => false,
    }
}

/// For a file's bytes, which may take long: no limit on the whole, only on each step.
fn transfer_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(TIMEOUT))
        .timeout_per_read(Some(TIMEOUT))
        .timeout_per_write(Some(TIMEOUT))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

fn answer(mut response: ureq::http::Response<ureq::Body>) -> Result<Answer> {
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse().ok());
    let body = response
        .body_mut()
        .with_config()
        .limit(ANSWER_LIMIT)
        .read_to_string()?;
    Ok(Answer {
        status,
        retry_after,
        body,
    })
}

impl Api {
    pub fn new(host: &str, team: &str, token: &str, d: &str, ua: &str) -> Self {
        Self {
            host: host.to_string(),
            team: team.to_string(),
            token: token.to_string(),
            d: d.to_string(),
            ua: ua.to_string(),
            agent: agent(),
            transfers: transfer_agent(),
            bucket: Mutex::new(Bucket::new(Instant::now())),
            refused: Mutex::default(),
            dead: AtomicBool::new(false),
            died: Notify::new(),
        }
    }

    pub fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Relaxed)
    }

    /// Stops everything: the session is over.
    pub fn die(&self, why: &str) {
        if !self.dead.swap(true, Ordering::Relaxed) {
            warn!("Slack ended the session: {why}");
            self.died.notify_one();
        }
    }

    /// Whether a web-client method may still be asked this run.
    pub fn allows(&self, method: &str) -> bool {
        !self.refused.lock().unwrap().contains(method)
    }

    fn cookie(&self) -> String {
        format!("d={}", self.d)
    }

    async fn wait_turn(&self, method: &str) -> Result<()> {
        loop {
            if self.is_dead() {
                bail!(Dead("stopped".into()));
            }
            let wait = self.bucket.lock().unwrap().take(Instant::now(), method);
            match wait {
                None => return Ok(()),
                Some(wait) => tokio::time::sleep(wait).await,
            }
        }
    }

    fn hold_for(&self, seconds: u64) {
        let seconds = seconds.clamp(1, 600);
        info!("Slack asked to wait {seconds} s");
        self.bucket
            .lock()
            .unwrap()
            .hold(Instant::now() + Duration::from_secs(seconds));
    }

    /// Calls `method` with `form` (the token is added); its answer when `ok`.
    pub async fn call(&self, method: &str, form: &[(&str, &str)]) -> Result<Value> {
        if web_client_only(method) && !self.allows(method) {
            bail!(Unavailable(method.to_string()));
        }
        let url = format!("https://{}/api/{method}", self.host);
        let mut fields: Vec<(String, String)> = vec![("token".into(), self.token.clone())];
        fields.extend(form.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        for _ in 0..TRIES {
            self.wait_turn(method).await?;
            let (agent, url, fields, ua, cookie) = (
                self.agent.clone(),
                url.clone(),
                fields.clone(),
                self.ua.clone(),
                self.cookie(),
            );
            let got = tokio::task::spawn_blocking(move || -> Result<Answer> {
                let response = agent
                    .post(&url)
                    .header("user-agent", &ua)
                    .header("cookie", &cookie)
                    .send_form(fields.iter().map(|(k, v)| (k.as_str(), v.as_str())))?;
                answer(response)
            })
            .await??;
            match self.judge(method, got)? {
                Some(value) => return Ok(value),
                None => continue,
            }
        }
        bail!("{method}: Slack kept asking to wait")
    }

    /// What an answer means: its value, None to try again (after waiting as told), or an error.
    fn judge(&self, method: &str, got: Answer) -> Result<Option<Value>> {
        if got.status == 429 {
            self.hold_for(got.retry_after.unwrap_or(30));
            return Ok(None);
        }
        let value: Value = match serde_json::from_str(&got.body) {
            Ok(value) => value,
            Err(_) if got.status >= 400 => bail!("{method}: HTTP {}", got.status),
            Err(e) => bail!("{method}: not Slack's answer ({e})"),
        };
        if value.get("ok").and_then(Value::as_bool) == Some(true) {
            return Ok(Some(value));
        }
        let code = value
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        if code == "ratelimited" {
            self.hold_for(got.retry_after.unwrap_or(30));
            return Ok(None);
        }
        if DEAD.contains(&code.as_str()) {
            self.die(&format!("{method}: {code}"));
            bail!(Dead(code));
        }
        if web_client_only(method) && REFUSED.contains(&code.as_str()) {
            info!("{method} isn't open to this workspace ({code}); going on without it");
            self.refused.lock().unwrap().insert(method.to_string());
            bail!(Unavailable(method.to_string()));
        }
        debug!("{method}: {code}");
        bail!(Failed {
            method: method.to_string(),
            code
        })
    }

    /// Slack's edge cache (`users/info` and the like), JSON in and out.
    pub async fn edge(&self, path: &str, mut body: Value) -> Result<Value> {
        let method = format!("edge:{path}");
        if !self.allows(&method) {
            bail!(Unavailable(method));
        }
        body["token"] = Value::String(self.token.clone());
        let url = format!("https://edgeapi.slack.com/cache/{}/{path}", self.team);
        for _ in 0..TRIES {
            self.wait_turn(&method).await?;
            let (agent, url, ua, cookie, body) = (
                self.agent.clone(),
                url.clone(),
                self.ua.clone(),
                self.cookie(),
                body.to_string(),
            );
            let got = tokio::task::spawn_blocking(move || -> Result<Answer> {
                let response = agent
                    .post(&url)
                    .header("user-agent", &ua)
                    .header("cookie", &cookie)
                    .header("content-type", "application/json")
                    .header("origin", "https://app.slack.com")
                    .send(body)?;
                answer(response)
            })
            .await??;
            if got.status == 429 {
                self.hold_for(got.retry_after.unwrap_or(30));
                continue;
            }
            let value: Value =
                serde_json::from_str(&got.body).map_err(|e| anyhow!("{method}: {e}"))?;
            if value.get("ok").and_then(Value::as_bool) == Some(true) {
                return Ok(value);
            }
            let code = value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            if DEAD.contains(&code.as_str()) {
                self.die(&format!("{method}: {code}"));
                bail!(Dead(code));
            }
            // (the edge cache is only a quicker way: anything else turns it off for the run)
            info!("{method}: {code}; using the plain API instead");
            self.refused.lock().unwrap().insert(method.clone());
            bail!(Unavailable(method));
        }
        bail!("{method}: Slack kept asking to wait")
    }

    /// A page of the workspace (its `ssb/redirect`), with the cookie.
    pub async fn page(&self, url: &str) -> Result<String> {
        if !host_of(url).is_some_and(|host| host == self.host) {
            bail!("not this workspace's page: {url}");
        }
        self.wait_turn("page").await?;
        let (agent, url, ua, cookie) = (
            self.agent.clone(),
            url.to_string(),
            self.ua.clone(),
            self.cookie(),
        );
        let got = tokio::task::spawn_blocking(move || -> Result<Answer> {
            answer(
                agent
                    .get(&url)
                    .header("user-agent", &ua)
                    .header("cookie", &cookie)
                    .call()?,
            )
        })
        .await??;
        if got.status >= 400 {
            bail!("HTTP {}", got.status);
        }
        Ok(got.body)
    }

    /// A file of a message (`url_private`), from files.slack.com only, into `to`; `progress`
    /// hears (bytes so far, of all) as it comes, and once it answers false (nobody wants the
    /// file any more) the download stops and leaves no half file.
    pub async fn download(
        &self,
        url: &str,
        to: &Path,
        progress: impl Fn(u64, u64) -> bool + Send + 'static,
    ) -> Result<()> {
        if host_of(url) != Some("files.slack.com") {
            bail!("a file from somewhere other than files.slack.com: {url}");
        }
        self.wait_turn("files").await?;
        let (agent, url, ua, cookie, token, to) = (
            self.transfers.clone(),
            url.to_string(),
            self.ua.clone(),
            self.cookie(),
            self.token.clone(),
            to.to_path_buf(),
        );
        let held = tokio::task::spawn_blocking(move || -> Result<Option<u64>> {
            let mut response = agent
                .get(&url)
                .header("user-agent", &ua)
                .header("cookie", &cookie)
                .header("authorization", &format!("Bearer {token}"))
                .call()?;
            let status = response.status().as_u16();
            if status == 429 {
                let wait = response
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok()?.trim().parse().ok());
                return Ok(Some(wait.unwrap_or(30)));
            }
            if status >= 400 {
                bail!("HTTP {status}");
            }
            let total = response
                .headers()
                .get("content-length")
                .and_then(|v| v.to_str().ok()?.parse().ok())
                .unwrap_or(0);
            let part = to.with_extension("part");
            let mut file = std::fs::File::create(&part)?;
            let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();
            let mut buffer = vec![0u8; 64 * 1024];
            let mut done = 0u64;
            loop {
                let n = reader.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                file.write_all(&buffer[..n])?;
                done += n as u64;
                if !progress(done, total.max(done)) {
                    drop(file);
                    let _ = std::fs::remove_file(&part);
                    bail!("stopped");
                }
            }
            file.sync_all()?;
            std::fs::rename(&part, &to)?;
            Ok(None)
        })
        .await??;
        if let Some(wait) = held {
            self.hold_for(wait);
            bail!("Slack is limiting file downloads; try again in a little while");
        }
        Ok(())
    }

    /// Posts a file's bytes to the address `files.getUploadURLExternal` gave.
    pub async fn upload<B: ureq::AsSendBody + Send + 'static>(
        &self,
        url: &str,
        body: B,
    ) -> Result<()> {
        if !host_of(url).is_some_and(|host| host.ends_with(".slack.com")) {
            bail!("an upload address outside Slack: {url}");
        }
        self.wait_turn("files").await?;
        let (agent, url, ua, cookie) = (
            self.transfers.clone(),
            url.to_string(),
            self.ua.clone(),
            self.cookie(),
        );
        let got = tokio::task::spawn_blocking(move || -> Result<Answer> {
            answer(
                agent
                    .post(&url)
                    .header("user-agent", &ua)
                    .header("cookie", &cookie)
                    .header("origin", "https://app.slack.com")
                    .header("content-type", "application/octet-stream")
                    .send(body)?,
            )
        })
        .await??;
        if got.status >= 400 {
            bail!("uploading: HTTP {}", got.status);
        }
        Ok(())
    }
}

/// A picture anyone may fetch (a workspace's icon, someone's avatar, a custom emoji), with
/// no cookie; at most `limit` bytes.
pub async fn fetch_public(url: &str, ua: &str, limit: u64) -> Result<Vec<u8>> {
    if !url.starts_with("https://") {
        bail!("not an https address: {url}");
    }
    if host_is_internal(url) {
        bail!("refusing an address inside our own network: {url}");
    }
    let (url, ua) = (url.to_string(), ua.to_string());
    tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let mut response = public_agent().get(&url).header("user-agent", &ua).call()?;
        let status = response.status().as_u16();
        if status >= 300 {
            bail!("HTTP {status}");
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()?;
        if bytes.is_empty() {
            bail!("HTTP {status} with nothing in it");
        }
        Ok(bytes)
    })
    .await?
}

/// The host of an https address.
pub fn host_of(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty() && !host.contains('@')).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bursts_of_four_then_one_per_400_ms() {
        let start = Instant::now();
        let mut bucket = Bucket::new(start);
        for _ in 0..4 {
            assert_eq!(bucket.take(start, "chat.postMessage"), None);
        }
        let wait = bucket.take(start, "chat.postMessage").unwrap();
        assert_eq!(wait, Duration::from_millis(400));
        assert_eq!(
            bucket.take(start + Duration::from_millis(400), "chat.postMessage"),
            None
        );
        assert!(
            bucket
                .take(start + Duration::from_millis(500), "users.info")
                .is_some()
        );
        // a while later the burst is back, but never more than four
        let later = start + Duration::from_secs(60);
        for _ in 0..4 {
            assert_eq!(bucket.take(later, "reactions.add"), None);
        }
        assert!(bucket.take(later, "reactions.add").is_some());
    }

    #[test]
    fn history_and_replies_keep_apart_and_slow_methods_more() {
        let start = Instant::now();
        let mut bucket = Bucket::new(start);
        assert_eq!(bucket.take(start, "conversations.history"), None);
        assert_eq!(
            bucket.take(start, "conversations.replies"),
            Some(Duration::from_millis(1200))
        );
        // (other calls aren't held up by them)
        assert_eq!(bucket.take(start, "chat.postMessage"), None);
        let next = start + Duration::from_millis(1200);
        assert_eq!(bucket.take(next, "conversations.replies"), None);
        assert_eq!(bucket.take(next, "emoji.list"), None);
        assert_eq!(
            bucket.take(next + Duration::from_secs(2), "emoji.list"),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            bucket.take(next + Duration::from_secs(2), "conversations.list"),
            None
        );
    }

    #[test]
    fn nothing_goes_while_slack_said_to_wait() {
        let start = Instant::now();
        let mut bucket = Bucket::new(start);
        bucket.hold(start + Duration::from_secs(30));
        bucket.hold(start + Duration::from_secs(10));
        assert_eq!(
            bucket.take(start + Duration::from_secs(5), "auth.test"),
            Some(Duration::from_secs(25))
        );
        assert_eq!(
            bucket.take(start + Duration::from_secs(30), "auth.test"),
            None
        );
    }

    #[test]
    fn answers_and_what_they_mean() {
        let api = Api::new("t.slack.com", "T1", "xoxc-1", "d%2B", "ua");
        let ok = |body: &str| Answer {
            status: 200,
            retry_after: None,
            body: body.into(),
        };
        assert!(
            api.judge("auth.test", ok(r#"{"ok":true,"user_id":"U1"}"#))
                .unwrap()
                .is_some()
        );
        // waited out, then tried again
        assert!(
            api.judge(
                "chat.postMessage",
                ok(r#"{"ok":false,"error":"ratelimited"}"#)
            )
            .unwrap()
            .is_none()
        );
        assert!(
            api.judge(
                "x",
                Answer {
                    status: 429,
                    retry_after: Some(2),
                    body: String::new()
                }
            )
            .unwrap()
            .is_none()
        );
        // an ordinary refusal
        let e = api
            .judge(
                "chat.postMessage",
                ok(r#"{"ok":false,"error":"channel_not_found"}"#),
            )
            .unwrap_err();
        assert!(is_code(&e, "channel_not_found"));
        // a web-client method refused: not asked again
        let e = api
            .judge(
                "client.counts",
                ok(r#"{"ok":false,"error":"team_is_restricted"}"#),
            )
            .unwrap_err();
        assert!(e.is::<Unavailable>());
        assert!(!api.allows("client.counts"));
        // the same refusal of an ordinary method is only a refusal
        let e = api
            .judge(
                "conversations.history",
                ok(r#"{"ok":false,"error":"not_allowed_token_type"}"#),
            )
            .unwrap_err();
        assert!(e.is::<Failed>());
        // a dead session stops everything
        assert!(!api.is_dead());
        let e = api
            .judge(
                "conversations.history",
                ok(r#"{"ok":false,"error":"invalid_auth"}"#),
            )
            .unwrap_err();
        assert!(e.is::<Dead>());
        assert!(api.is_dead());
    }

    #[test]
    fn the_user_agent_is_zens_firefox() {
        let ini = "[App]\nVendor=Zen\nVersion=1.17.3b\n\n[Gecko]\nMinVersion=146.0.1\nMaxVersion=146.0.1\n";
        assert_eq!(
            user_agent(ini),
            "Mozilla/5.0 (X11; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0"
        );
        assert!(user_agent("").contains(&format!("Firefox/{FIREFOX}.0")));
        assert_eq!(encode("?a=b&c d/é"), "%3Fa%3Db%26c%20d%2F%C3%A9");
        assert_eq!(
            host_of("https://files.slack.com/files-pri/T1-F1/x.png"),
            Some("files.slack.com")
        );
        assert_eq!(host_of("https://evil.com@files.slack.com/"), None);
        assert_eq!(host_of("http://files.slack.com/"), None);
    }
}
