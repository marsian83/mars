use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use super::LARGEST_FILE_BYTES;
use super::address::host_of;
use super::agents::picture_agent;
use super::answer::{Answer, RETRY_AFTER_DEFAULT};
use super::client::Api;
use crate::file_name::Part;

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
    if total > LARGEST_FILE_BYTES {
        bail!("bigger than any file Slack keeps ({total} bytes)");
    }
    let part = Part::of(&fetch.to);
    let reader = response
        .body_mut()
        .with_config()
        .limit(LARGEST_FILE_BYTES)
        .reader();
    write_part(&part.path, reader, total, progress)?;
    part.put_in_place(&fetch.to)?;
    Ok(None)
}

fn write_part(
    part: &Path,
    mut reader: impl Read,
    total: u64,
    progress: &impl Fn(u64, u64) -> bool,
) -> Result<()> {
    let mut file = std::fs::File::create(part)?;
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
            bail!("stopped");
        }
    }
    file.sync_all()?;
    Ok(())
}

pub(in crate::slack) async fn fetch_public(url: &str, ua: &str, limit: u64) -> Result<Vec<u8>> {
    if !url.starts_with("https://") {
        bail!("not an https address: {url}");
    }
    let (url, ua) = (url.to_string(), ua.to_string());
    tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
        let mut response = picture_agent().get(&url).header("user-agent", &ua).call()?;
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
