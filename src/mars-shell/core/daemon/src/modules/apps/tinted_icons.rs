use std::convert::Infallible;
use std::fs;
use std::future;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use mars_fetch::http::{self, Http, HttpErr};
use serde::Deserialize;
use thiserror::Error;
use tokio::sync::watch;
use tokio::time;

use crate::util::xdg;

const URL: &str = "https://raw.githubusercontent.com/marsian83/mars-tinted-icons/main/icons.json";
const FOLDER: &str = "mars/tinted-icons";
const UNFINISHED: &str = "icons.tmp";
const EXTENSION: &str = "json";
const CHECKED_EVERY: Duration = Duration::from_hours(7 * 24);
const ASKED_AGAIN_AFTER: Duration = Duration::from_mins(15);
const READABLE_VERSION: u32 = 1;
const MOST_ICONS: usize = 2000;
const MOST_IDS: usize = 32;
const MOST_PATHS: usize = 64;
const LONGEST_PATH: usize = 32 * 1024;
const PATH_LETTERS: &str = "MmLlHhVvCcSsQqTtAaZzEe";
const PATH_PUNCTUATION: &str = " ,.+-\n";

#[derive(Deserialize)]
struct IconSet {
    version: u32,
    icons: Vec<Icon>,
}

#[derive(Deserialize)]
struct Icon {
    ids: Vec<String>,
    paths: Vec<IconPath>,
}

#[derive(Deserialize)]
struct IconPath {
    d: String,
}

#[derive(Debug, Error)]
enum FetchError {
    #[error("{0}")]
    Http(#[from] HttpErr),
    #[error("not a set of icons: {0}")]
    Unreadable(#[from] serde_json::Error),
    #[error("a set of icons with parts Mars doesn't draw")]
    Unusable,
    #[error("{0}")]
    Unkept(#[from] io::Error),
}

struct Kept {
    file: PathBuf,
    checked: SystemTime,
}

impl Kept {
    #[must_use]
    fn newest_in(folder: &Path) -> Option<Kept> {
        sets_in(folder)
            .filter_map(|file| {
                let checked = fs::metadata(&file).and_then(|meta| meta.modified()).ok()?;
                Some(Kept { file, checked })
            })
            .max_by_key(|kept| kept.checked)
    }

    #[must_use]
    fn due_in(&self) -> Duration {
        CHECKED_EVERY.saturating_sub(self.checked.elapsed().unwrap_or_default())
    }
}

impl Icon {
    #[must_use]
    fn is_drawable(&self) -> bool {
        (1..=MOST_IDS).contains(&self.ids.len())
            && (1..=MOST_PATHS).contains(&self.paths.len())
            && self.paths.iter().all(IconPath::is_drawable)
    }
}

impl IconPath {
    #[must_use]
    fn is_drawable(&self) -> bool {
        let is_path_data = |c: char| {
            c.is_ascii_digit() || PATH_LETTERS.contains(c) || PATH_PUNCTUATION.contains(c)
        };
        self.d.len() <= LONGEST_PATH && self.d.chars().all(is_path_data)
    }
}

fn sets_in(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|file| file.extension().is_some_and(|ending| ending == EXTENSION))
}

fn checked_set(answer: &[u8]) -> Result<(), FetchError> {
    let set: IconSet = serde_json::from_slice(answer)?;
    let usable = set.version == READABLE_VERSION
        && (1..=MOST_ICONS).contains(&set.icons.len())
        && set.icons.iter().all(Icon::is_drawable);
    usable.then_some(()).ok_or(FetchError::Unusable)
}

fn fetched(http: &dyn Http, folder: &Path) -> Result<(), FetchError> {
    let answer = http.get(URL)?;
    checked_set(&answer)?;
    if let Some(kept) = Kept::newest_in(folder)
        && fs::read(&kept.file).is_ok_and(|text| text == answer)
    {
        let file = fs::File::options().write(true).open(&kept.file)?;
        return Ok(file.set_modified(SystemTime::now())?);
    }
    fs::create_dir_all(folder)?;
    let older: Vec<PathBuf> = sets_in(folder).collect();
    let named = jiff::Timestamp::now().as_millisecond().to_string();
    let temporary = folder.join(UNFINISHED);
    fs::write(&temporary, &answer)?;
    fs::rename(&temporary, folder.join(named).with_extension(EXTENSION))?;
    for file in older {
        fs::remove_file(file)?;
    }
    Ok(())
}

async fn off_the_runtime<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work)
        .await
        .expect("reading and fetching icons never panics")
}

pub(super) async fn kept_fresh(
    mut wanted: watch::Receiver<bool>,
    shown: watch::Sender<Option<PathBuf>>,
) -> Infallible {
    let folder = xdg::cache().join(FOLDER);
    loop {
        let next_look = if *wanted.borrow_and_update() {
            Some(fresh_set_shown(&folder, &shown).await)
        } else {
            show(&shown, None);
            None
        };
        let due = async {
            match next_look {
                Some(wait) => time::sleep(wait).await,
                None => future::pending().await,
            }
        };
        tokio::select! {
            () = due => {}
            changed = wanted.changed() => if changed.is_err() {
                return future::pending().await;
            }
        }
    }
}

fn show(shown: &watch::Sender<Option<PathBuf>>, newest: Option<PathBuf>) {
    shown.send_if_modified(|file| {
        let changes = *file != newest;
        *file = newest;
        changes
    });
}

async fn fresh_set_shown(folder: &Path, shown: &watch::Sender<Option<PathBuf>>) -> Duration {
    let newest = || {
        let folder = folder.to_owned();
        off_the_runtime(move || Kept::newest_in(&folder))
    };
    if let Some(kept) = newest().await {
        let due_in = kept.due_in();
        show(shown, Some(kept.file));
        if !due_in.is_zero() {
            return due_in;
        }
    }
    let into = folder.to_owned();
    let answer = off_the_runtime(move || fetched(http::from_env().as_ref(), &into)).await;
    if let Err(error) = answer {
        log::info!("tinted icons: {error}");
        return ASKED_AGAIN_AFTER;
    }
    match newest().await {
        Some(kept) => {
            let due_in = kept.due_in();
            show(shown, Some(kept.file));
            due_in
        }
        None => ASKED_AGAIN_AFTER,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn set_of(icon: &Value) -> Vec<u8> {
        json!({"version": 1, "icons": [icon]})
            .to_string()
            .into_bytes()
    }

    fn icon_drawn_as(d: &str) -> Value {
        json!({"ids": ["alice"], "paths": [{"d": d}]})
    }

    #[test]
    fn a_set_of_plain_paths_is_kept() {
        let set = set_of(&icon_drawn_as("M1.5-2e-3 4,5aZ"));
        assert!(checked_set(&set).is_ok());
    }

    #[test]
    fn a_set_that_could_hold_anything_but_paths_is_refused() {
        for refused in [
            icon_drawn_as("M0 0\"/><image href=\"file:///etc/passwd"),
            icon_drawn_as(&"M0 0".repeat(LONGEST_PATH)),
            json!({"ids": [], "paths": [{"d": "M0 0"}]}),
            json!({"ids": ["alice"], "paths": []}),
        ] {
            assert!(checked_set(&set_of(&refused)).is_err(), "{refused}");
        }
        let newer = json!({"version": 2, "icons": [icon_drawn_as("M0 0")]}).to_string();
        assert!(checked_set(newer.as_bytes()).is_err());
        assert!(checked_set(b"<html>").is_err());
    }
}
