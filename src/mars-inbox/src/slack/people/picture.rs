use std::path::{Path, PathBuf};
use std::time::Instant;

use log::debug;

use crate::file_name::write_whole;
use crate::slack::{Sl, api, availability, cached, named_after};

const PICTURE_BYTES: u64 = 2 << 20;
static FETCHING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

pub(super) fn picture_file(dir: &Path, id: &str, url: &str) -> PathBuf {
    dir.join(format!("{id}-{}.jpg", named_after(url)))
}

pub(in crate::slack) fn picture(sl: &Sl, id: &str) -> String {
    let Some(url) = sl
        .people
        .get(id)
        .map(|p| p.image)
        .filter(|url| !url.is_empty())
    else {
        return String::new();
    };
    let file = picture_file(&sl.pictures, id, &url);
    if let Some(cached) = cached(&file) {
        return cached;
    }
    let Ok(sl) = sl.arc() else {
        return String::new();
    };
    let id = id.to_string();
    let asked = format!("{id} {url}");
    if !sl.people.pictures_asked.begin(&asked, Instant::now()) {
        return String::new();
    }
    tokio::spawn(async move {
        let Ok(_turn) = FETCHING.acquire().await else {
            return;
        };
        let fetched = api::fetch_public(&url, &sl.ua, PICTURE_BYTES)
            .await
            .and_then(|bytes| Ok(write_whole(&file, &bytes)?));
        sl.people
            .pictures_asked
            .ended(&asked, fetched.is_ok(), Instant::now());
        match fetched {
            Ok(()) => {
                for chat in sl.chats_with_person(&id) {
                    sl.chat_changed(&chat).await;
                }
                if id == sl.me_id() {
                    availability::changed(&sl, &id).await;
                }
            }
            Err(e) => debug!("{id}'s picture: {e:#}"),
        }
    });
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slack::people::{Person, learn};
    use crate::store::Store;

    #[tokio::test]
    async fn an_older_picture_that_comes_late_is_not_shown_for_a_newer_one() {
        let sl = Sl::for_tests(Store::in_memory().unwrap());
        std::fs::create_dir_all(&sl.pictures).unwrap();
        let with = |image: &str| Person {
            name: "Alice".into(),
            image: image.into(),
            ..Person::default()
        };
        let [old, new] = ["http://a/old.jpg", "http://a/new.jpg"];
        let old_file = picture_file(&sl.pictures, "U-pictured", old);
        let new_file = picture_file(&sl.pictures, "U-pictured", new);
        learn(&sl, "U-pictured", with(old)).await;
        std::fs::write(&old_file, "old").unwrap();
        assert_eq!(picture(&sl, "U-pictured"), old_file.to_string_lossy());

        learn(&sl, "U-pictured", with(new)).await;
        assert!(!old_file.exists());
        std::fs::write(&old_file, "old, late").unwrap();
        assert_eq!(picture(&sl, "U-pictured"), "");
        std::fs::write(&new_file, "new").unwrap();
        assert_eq!(picture(&sl, "U-pictured"), new_file.to_string_lossy());
        for file in [old_file, new_file] {
            std::fs::remove_file(file).unwrap();
        }
    }
}
