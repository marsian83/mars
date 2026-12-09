use crate::lock::lock;
use std::path::{Path, PathBuf};

use log::debug;

use crate::slack::{Sl, api, availability, cached};

const PICTURE_BYTES: u64 = 2 << 20;
static FETCHING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

pub(super) fn picture_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.jpg"))
}

pub(in crate::slack) fn picture(sl: &Sl, id: &str) -> String {
    let file = picture_file(&sl.pictures, id);
    if let Some(cached) = cached(&file) {
        return cached;
    }
    let Some(url) = sl
        .people
        .get(id)
        .map(|p| p.image)
        .filter(|url| !url.is_empty())
    else {
        return String::new();
    };
    if !lock(&sl.people.pictures_asked).insert(id.to_string()) {
        return String::new();
    }
    let Ok(sl) = sl.arc() else {
        return String::new();
    };
    let id = id.to_string();
    tokio::spawn(async move {
        let Ok(_turn) = FETCHING.acquire().await else {
            return;
        };
        match api::fetch_public(&url, &sl.ua, PICTURE_BYTES).await {
            Ok(bytes) => {
                let part = file.with_extension("part");
                if std::fs::write(&part, bytes)
                    .and_then(|()| std::fs::rename(&part, &file))
                    .is_ok()
                {
                    for chat in sl.chats_with_person(&id) {
                        sl.chat_changed(&chat).await;
                    }
                    if id == sl.me_id() {
                        availability::changed(&sl, &id).await;
                    }
                }
            }
            Err(e) => debug!("{id}'s picture: {e:#}"),
        }
    });
    String::new()
}
