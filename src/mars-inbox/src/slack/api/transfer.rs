use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use super::address::{host_is_internal, host_of};
use super::agents::public_agent;
use super::answer::{Answer, RETRY_AFTER_DEFAULT};
use super::client::Api;

const CHUNK: usize = 64 * 1024;

struct Fetch {
    url: String,
    ua: String,
    cookie: String,
    token: String,
    to: PathBuf,
}

impl Api {
    pub(in crate::slack) async fn download(
        &self,
        url: &str,
        to: &Path,
        progress: impl Fn(u64, u64) -> bool + Send + 'static,
    ) -> Result<()> {
        if host_of(url) != Some("files.slack.com") {
            bail!("a file from somewhere other than files.slack.com: {url}");
        }
        self.wait_turn("files").await?;
        let agent = self.transfers.clone();
        let fetch = Fetch {
            url: url.to_string(),
            ua: self.ua.clone(),
            cookie: self.cookie(),
            token: self.token.clone(),
            to: to.to_path_buf(),
        };
        let held =
            tokio::task::spawn_blocking(move || fetch_file(&agent, &fetch, &progress)).await??;
        if let Some(wait) = held {
            self.hold_for(wait);
            bail!("Slack is limiting file downloads; try again in a little while");
        }
        Ok(())
    }

    pub(in crate::slack) async fn upload<B: ureq::AsSendBody + Send + 'static>(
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
            Answer::read(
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

fn fetch_file(
    agent: &ureq::Agent,
    fetch: &Fetch,
    progress: &impl Fn(u64, u64) -> bool,
) -> Result<Option<u64>> {
    let mut response = agent
        .get(&fetch.url)
        .header("user-agent", &fetch.ua)
        .header("cookie", &fetch.cookie)
        .header("authorization", &format!("Bearer {}", fetch.token))
        .call()?;
    let status = response.status().as_u16();
    if status == 429 {
        let wait = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()?.trim().parse().ok());
        return Ok(Some(wait.unwrap_or(RETRY_AFTER_DEFAULT)));
    }
    if status >= 400 {
        bail!("HTTP {status}");
    }
    let total = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse().ok())
        .unwrap_or(0);
    let part = fetch.to.with_extension("part");
    let mut file = std::fs::File::create(&part)?;
    let mut reader = response.body_mut().with_config().limit(u64::MAX).reader();
    let mut buffer = vec![0u8; CHUNK];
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
            std::fs::remove_file(&part).ok();
            bail!("stopped");
        }
    }
    file.sync_all()?;
    std::fs::rename(&part, &fetch.to)?;
    Ok(None)
}

pub(in crate::slack) async fn fetch_public(url: &str, ua: &str, limit: u64) -> Result<Vec<u8>> {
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
