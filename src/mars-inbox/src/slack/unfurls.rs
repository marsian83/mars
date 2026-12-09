//! Link and message previews: Slack unfurls a link into the message's `attachments`; the
//! first one fills the same fields a link's preview has elsewhere (`url`, `title`,
//! `description`, `thumb`). A message's unfurl (a link to another Slack message) is titled
//! with its author. The picture is fetched once into the cache, and the message comes again
//! once it's here.

use log::debug;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{Sl, emoji};
use crate::store::Shown;

const PICTURE_BYTES: u64 = 4 << 20;

/// What a message's first unfurl shows: (address, title, description, picture's address).
pub fn unfurl(raw: &Value) -> Option<(String, String, String, String)> {
    let attachment = raw
        .get("attachments")
        .and_then(Value::as_array)?
        .iter()
        .find(|a| {
            ["original_url", "from_url", "title_link"]
                .iter()
                .any(|key| {
                    a.get(*key)
                        .and_then(Value::as_str)
                        .is_some_and(|url| !url.is_empty())
                })
        })?;
    let text = |key: &str| {
        attachment
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let first = |keys: &[&str]| {
        keys.iter()
            .map(|key| text(key))
            .find(|value| !value.is_empty())
            .unwrap_or_default()
    };
    let message = attachment
        .get("is_msg_unfurl")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let url = first(&["original_url", "from_url", "title_link"]);
    let title = if message {
        first(&["author_name", "title"])
    } else {
        first(&["title", "service_name"])
    };
    let description = text("text");
    let picture = first(&["image_url", "thumb_url"]);
    Some((url, title, description, picture))
}

/// Where a preview's picture is kept: named after its address.
fn picture_file(sl: &Sl, url: &str) -> std::path::PathBuf {
    let digest = Sha256::digest(url.as_bytes());
    emoji::file(
        &sl.cache_dir.join("previews"),
        &crate::store::hex(&digest[..12]),
        url,
    )
}

/// A preview's picture as a file, or "" (fetched in the background the first time; the
/// message is told again once it's here).
fn picture(sl: &Sl, chat: &str, message: &str, url: &str) -> String {
    let file = picture_file(sl, url);
    if let Some(cached) = super::cached(&file) {
        return cached;
    }
    if !url.starts_with("https://") || !sl.previews_asked.lock().unwrap().insert(url.to_string()) {
        return String::new();
    }
    let Ok(sl) = sl.arc() else {
        return String::new();
    };
    let (chat, message, url) = (chat.to_string(), message.to_string(), url.to_string());
    tokio::spawn(async move {
        let fetched = super::api::fetch_public(&url, &sl.ua, PICTURE_BYTES)
            .await
            .and_then(|bytes| {
                std::fs::create_dir_all(file.parent().unwrap_or(&sl.cache_dir))?;
                let part = file.with_extension("part");
                std::fs::write(&part, bytes)?;
                std::fs::rename(&part, &file)?;
                Ok(())
            });
        match fetched {
            Ok(()) => sl.announce(&chat, &message).await,
            Err(e) => debug!("a preview's picture {url}: {e:#}"),
        }
    });
    String::new()
}

/// Fills a text message's preview from its first unfurl.
pub fn dress(sl: &Sl, chat: &str, raw: &Value, shown: &mut Shown) {
    if shown.kind != "text" {
        return;
    }
    let Some((url, title, description, picture_url)) = unfurl(raw) else {
        return;
    };
    shown.url = url;
    shown.title = title;
    shown.description = description;
    if !picture_url.is_empty() {
        shown.thumb = picture(sl, chat, &shown.id, &picture_url);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn link_and_message_unfurls() {
        let link = json!({"attachments": [{"fallback": "x"}, {"original_url": "https://ex.com/a", "title": "Example", "text": "A page",
            "service_name": "ex.com", "image_url": "https://ex.com/a.png"}]});
        assert_eq!(
            unfurl(&link),
            Some((
                "https://ex.com/a".into(),
                "Example".into(),
                "A page".into(),
                "https://ex.com/a.png".into()
            ))
        );
        let message = json!({"attachments": [{"is_msg_unfurl": true, "from_url": "https://x.slack.com/archives/C1/p1", "author_name": "Alice",
            "text": "lunch?", "footer": "Posted in #general"}]});
        assert_eq!(
            unfurl(&message),
            Some((
                "https://x.slack.com/archives/C1/p1".into(),
                "Alice".into(),
                "lunch?".into(),
                String::new()
            ))
        );
        assert_eq!(
            unfurl(&json!({"attachments": [{"fallback": "Deployed", "color": "good"}]})),
            None
        );
        let sl = Sl::for_tests(crate::store::Store::in_memory().unwrap());
        let mut shown = Shown {
            kind: "image".into(),
            title: "IMG_1.jpg".into(),
            ..Shown::default()
        };
        dress(&sl, "C1", &message, &mut shown);
        assert_eq!(shown.title, "IMG_1.jpg", "a file's title stays");
        let mut shown = Shown {
            kind: "text".into(),
            ..Shown::default()
        };
        dress(&sl, "C1", &message, &mut shown);
        assert_eq!(
            (
                shown.url.as_str(),
                shown.title.as_str(),
                shown.description.as_str()
            ),
            ("https://x.slack.com/archives/C1/p1", "Alice", "lunch?")
        );
    }
}
