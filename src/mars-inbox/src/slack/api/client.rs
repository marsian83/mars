use crate::lock::lock;
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow, bail};
use log::{debug, info, warn};
use serde_json::Value;
use tokio::sync::Notify;

use super::address::host_of;
use super::agents::{agent, transfer_agent};
use super::answer::{Answer, RETRY_AFTER_DEFAULT};
use super::bucket::Bucket;
use super::errors::{DEAD, Dead, Failed, REFUSED, Unavailable, web_client_only};

const TRIES: usize = 3;
const SHORTEST_HOLD: u64 = 1;
const LONGEST_HOLD: u64 = 600;

pub(in crate::slack) struct Api {
    pub host: String,
    pub team: String,
    pub token: String,
    pub d: String,
    pub ua: String,
    agent: ureq::Agent,
    pub(super) transfers: ureq::Agent,
    bucket: Mutex<Bucket>,
    refused: Mutex<HashSet<String>>,
    dead: AtomicBool,
    pub died: Notify,
}

impl Api {
    pub(in crate::slack) fn new(host: &str, team: &str, token: &str, d: &str, ua: &str) -> Self {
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

    pub(in crate::slack) fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Relaxed)
    }

    pub(in crate::slack) fn die(&self, why: &str) {
        if !self.dead.swap(true, Ordering::Relaxed) {
            warn!("Slack ended the session: {why}");
            self.died.notify_one();
        }
    }

    pub(in crate::slack) fn allows(&self, method: &str) -> bool {
        !lock(&self.refused).contains(method)
    }

    pub(super) fn cookie(&self) -> String {
        format!("d={}", self.d)
    }

    pub(super) async fn wait_turn(&self, method: &str) -> Result<()> {
        loop {
            if self.is_dead() {
                bail!(Dead("stopped".into()));
            }
            let wait = lock(&self.bucket).take(Instant::now(), method);
            match wait {
                None => return Ok(()),
                Some(wait) => tokio::time::sleep(wait).await,
            }
        }
    }

    pub(super) fn hold_for(&self, seconds: u64) {
        let seconds = seconds.clamp(SHORTEST_HOLD, LONGEST_HOLD);
        info!("Slack asked to wait {seconds} s");
        lock(&self.bucket).hold(Instant::now() + Duration::from_secs(seconds));
    }

    pub(in crate::slack) async fn call(
        &self,
        method: &str,
        form: &[(&str, &str)],
    ) -> Result<Value> {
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
                Answer::read(response)
            })
            .await??;
            if let Some(value) = self.judge(method, &got)? {
                return Ok(value);
            }
        }
        bail!("{method}: Slack kept asking to wait")
    }

    fn judge(&self, method: &str, got: &Answer) -> Result<Option<Value>> {
        if got.status == 429 {
            self.hold_for(got.retry_after.unwrap_or(RETRY_AFTER_DEFAULT));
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
            self.hold_for(got.retry_after.unwrap_or(RETRY_AFTER_DEFAULT));
            return Ok(None);
        }
        if DEAD.contains(&code.as_str()) {
            self.die(&format!("{method}: {code}"));
            bail!(Dead(code));
        }
        if web_client_only(method) && REFUSED.contains(&code.as_str()) {
            info!("{method} isn't open to this workspace ({code}); going on without it");
            lock(&self.refused).insert(method.to_string());
            bail!(Unavailable(method.to_string()));
        }
        debug!("{method}: {code}");
        bail!(Failed {
            method: method.to_string(),
            code
        })
    }

    pub(in crate::slack) async fn edge(&self, path: &str, mut body: Value) -> Result<Value> {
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
                Answer::read(response)
            })
            .await??;
            if got.status == 429 {
                self.hold_for(got.retry_after.unwrap_or(RETRY_AFTER_DEFAULT));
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
            info!("{method}: {code}; using the plain API instead");
            lock(&self.refused).insert(method.clone());
            bail!(Unavailable(method));
        }
        bail!("{method}: Slack kept asking to wait")
    }

    pub(in crate::slack) async fn page(&self, url: &str) -> Result<String> {
        if host_of(url).is_none_or(|host| host != self.host) {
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
            Answer::read(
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
}

#[cfg(test)]
mod tests {
    use super::super::errors::is_code;
    use super::*;

    fn api() -> Api {
        Api::new("t.slack.com", "T1", "xoxc-1", "d%2B", "ua")
    }

    fn ok(body: &str) -> Answer {
        Answer {
            status: 200,
            retry_after: None,
            body: body.into(),
        }
    }

    #[test]
    fn an_ok_answer_is_its_value() {
        assert!(
            api()
                .judge("auth.test", &ok(r#"{"ok":true,"user_id":"U1"}"#))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn a_rate_limit_is_waited_out_then_tried_again() {
        let api = api();
        assert!(
            api.judge(
                "chat.postMessage",
                &ok(r#"{"ok":false,"error":"ratelimited"}"#)
            )
            .unwrap()
            .is_none()
        );
        assert!(
            api.judge(
                "x",
                &Answer {
                    status: 429,
                    retry_after: Some(2),
                    body: String::new()
                }
            )
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn an_ordinary_refusal_is_failed_with_slacks_code() {
        let e = api()
            .judge(
                "chat.postMessage",
                &ok(r#"{"ok":false,"error":"channel_not_found"}"#),
            )
            .unwrap_err();
        assert!(is_code(&e, "channel_not_found"));
    }

    #[test]
    fn a_refused_web_client_method_is_not_asked_again() {
        let api = api();
        let e = api
            .judge(
                "client.counts",
                &ok(r#"{"ok":false,"error":"team_is_restricted"}"#),
            )
            .unwrap_err();
        assert!(e.is::<Unavailable>());
        assert!(!api.allows("client.counts"));
        let e = api
            .judge(
                "conversations.history",
                &ok(r#"{"ok":false,"error":"not_allowed_token_type"}"#),
            )
            .unwrap_err();
        assert!(e.is::<Failed>());
    }

    #[test]
    fn these_answers_dont_end_the_session() {
        let api = api();
        api.judge(
            "chat.postMessage",
            &ok(r#"{"ok":false,"error":"ratelimited"}"#),
        )
        .unwrap();
        api.judge(
            "chat.postMessage",
            &ok(r#"{"ok":false,"error":"channel_not_found"}"#),
        )
        .unwrap_err();
        api.judge(
            "client.counts",
            &ok(r#"{"ok":false,"error":"team_is_restricted"}"#),
        )
        .unwrap_err();
        api.judge(
            "conversations.history",
            &ok(r#"{"ok":false,"error":"not_allowed_token_type"}"#),
        )
        .unwrap_err();
        assert!(!api.is_dead());
    }

    #[test]
    fn a_dead_session_stops_everything() {
        let api = api();
        assert!(!api.is_dead());
        let e = api
            .judge(
                "conversations.history",
                &ok(r#"{"ok":false,"error":"invalid_auth"}"#),
            )
            .unwrap_err();
        assert!(e.is::<Dead>());
        assert!(api.is_dead());
    }
}
