use crate::lock::lock;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};

use super::{Tg, sync};

const MATCHES: usize = 50;
const MIN_QUERY_CHARS: usize = 2;
const WAIT: Duration = Duration::from_secs(5);
const AGAIN_AFTER: Duration = Duration::from_mins(1);
static LAST: Mutex<Option<(String, String, Instant)>> = Mutex::new(None);

pub(super) async fn fetch(tg: &Tg, chat: &str, query: &str) -> Result<()> {
    let query = query.trim();
    if query.chars().count() < MIN_QUERY_CHARS {
        return Ok(());
    }
    {
        let mut last = lock(&LAST);
        if last
            .as_ref()
            .is_some_and(|(c, q, at)| c == chat && q == query && at.elapsed() < AGAIN_AFTER)
        {
            return Ok(());
        }
        *last = Some((chat.to_string(), query.to_string(), Instant::now()));
    }
    let brought = tokio::time::timeout(WAIT, matches(tg, chat, query))
        .await
        .unwrap_or_else(|_| Err(anyhow!("Telegram's matches didn't come")));
    if brought.is_err() {
        let mut last = lock(&LAST);
        if last
            .as_ref()
            .is_some_and(|(c, q, _)| c == chat && q == query)
        {
            *last = None;
        }
    }
    brought
}

async fn matches(tg: &Tg, chat: &str, query: &str) -> Result<()> {
    let client = tg.client()?;
    let mut kept = 0;
    if chat.is_empty() {
        let mut found = client.search_all_messages().query(query).limit(MATCHES);
        while let Some(message) = found.next().await? {
            kept += usize::from(sync::keep(tg, &message, false)?);
        }
    } else {
        let peer = sync::peer_ref(tg, chat).await?;
        let mut found = client.search_messages(peer).query(query).limit(MATCHES);
        while let Some(message) = found.next().await? {
            kept += usize::from(sync::keep(tg, &message, false)?);
        }
    }
    if kept > 0 {
        log::info!("search: {kept} older messages fetched");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::store::Store;
    use crate::telegram::session::SqlSession;

    #[tokio::test]
    async fn a_search_that_failed_is_asked_again_at_once() {
        let tg = Tg::new(
            Store::in_memory().unwrap(),
            SqlSession::open(Path::new(":memory:")).unwrap(),
            PathBuf::new(),
            PathBuf::new(),
        );
        assert!(fetch(&tg, "", "lunch").await.is_err());
        assert!(fetch(&tg, "", "lunch").await.is_err());
    }
}
