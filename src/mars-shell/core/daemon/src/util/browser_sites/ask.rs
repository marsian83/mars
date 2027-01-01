use std::io;
use std::path::Path;
use std::time::Duration;

use serde::de::DeserializeOwned;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::UnixStream;
use tokio::time;

use super::Browser;

const ANSWER_TIMEOUT: Duration = Duration::from_millis(500);
const LONGEST_ANSWER_BYTES: u64 = 8 * 1024 * 1024;

pub async fn ask<T: DeserializeOwned>(socket: &Path, request: &str) -> Option<T> {
    answer(socket, None, request, ANSWER_TIMEOUT).await
}

pub async fn ask_browser<T: DeserializeOwned>(browser: &Browser, request: &str) -> Option<T> {
    ask_browser_within(browser, request, ANSWER_TIMEOUT).await
}

pub async fn ask_browser_within<T: DeserializeOwned>(
    browser: &Browser,
    request: &str,
    longest: Duration,
) -> Option<T> {
    answer(&browser.socket, Some(browser.pid), request, longest).await
}

async fn answer<T: DeserializeOwned>(
    socket: &Path,
    peer: Option<u32>,
    request: &str,
    longest: Duration,
) -> Option<T> {
    let line = time::timeout(longest, answer_line(socket, peer, request))
        .await
        .ok()?
        .ok()?;
    serde_json::from_str(&line).ok()
}

async fn answer_line(socket: &Path, peer: Option<u32>, request: &str) -> io::Result<String> {
    let mut stream = UnixStream::connect(socket).await?;
    if let Some(pid) = peer
        && stream.peer_cred()?.pid() != i32::try_from(pid).ok()
    {
        return Err(io::Error::other("the socket isn't the browser's"));
    }
    stream.write_all(format!("{request}\n").as_bytes()).await?;
    let mut line = String::new();
    BufReader::new(stream.take(LONGEST_ANSWER_BYTES))
        .read_line(&mut line)
        .await?;
    Ok(line)
}
