use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use log::debug;
use serde_json::Value;
use tokio::time;

use super::{Sl, api, cached, emoji, text};
use crate::file_name::write_whole;
use crate::lock::lock;

const EMOJI_BYTES: u64 = 512 << 10;
const RELOAD_AFTER: Duration = Duration::from_secs(1);

impl Sl {
    pub(super) fn emoji_file(&self, name: &str) -> String {
        let Some(emoji::Custom::Picture(url)) = lock(&self.custom).get(name).cloned() else {
            return String::new();
        };
        let file = emoji::file(&self.emoji_dir, name, &url);
        if let Some(cached) = cached(&file) {
            return cached;
        }
        let Ok(sl) = self.arc() else {
            return String::new();
        };
        if !self.emoji_asked.begin(name, Instant::now()) {
            return String::new();
        }
        let name = name.to_string();
        tokio::spawn(async move { fetch_emoji(&sl, &name, &url, &file).await });
        String::new()
    }
}

async fn fetch_emoji(sl: &Sl, name: &str, url: &str, file: &Path) {
    let fetched = api::fetch_public(url, &sl.ua, EMOJI_BYTES)
        .await
        .and_then(|bytes| {
            fs::create_dir_all(&sl.emoji_dir)?;
            write_whole(file, &bytes)?;
            Ok(())
        });
    sl.emoji_asked.ended(name, fetched.is_ok(), Instant::now());
    match fetched {
        Ok(()) => {
            if !sl.emoji_reload.swap(true, Ordering::Relaxed) {
                time::sleep(RELOAD_AFTER).await;
                sl.emoji_reload.store(false, Ordering::Relaxed);
                if let Some(bus) = sl.bus.get() {
                    bus.history("").await;
                }
            }
        }
        Err(e) => debug!("emoji {url}: {e:#}"),
    }
}

pub(crate) fn emoji_wanted(sl: &Sl, message: &Value) {
    let read = text::read_message(message, &sl.names());
    for name in read.emoji {
        sl.emoji_file(&name);
    }
    for reaction in message
        .get("reactions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(name) = reaction.get("name").and_then(Value::as_str)
            && sl.is_custom(name)
        {
            sl.emoji_file(name);
        }
    }
}
