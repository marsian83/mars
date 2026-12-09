use std::fs;
use std::path::{Path, PathBuf};

use mars_fetch::http::hex;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::super::text;
use crate::util::py;

const MISS_RETRY_SECS: f64 = 24.0 * 3600.0;

const CACHE_VERSION: i64 = 5;

const CACHE_LENGTH_STEP_SECS: f64 = 5.0;

#[must_use]
fn cache_key(artist: &str, title: &str, length: f64, music: Option<f64>) -> String {
    let text = format!(
        "{CACHE_VERSION}\n{artist}\n{title}\n{}\n{}",
        py::round(length / CACHE_LENGTH_STEP_SECS),
        py::round(music.unwrap_or(0.0) / CACHE_LENGTH_STEP_SECS)
    )
    .to_lowercase();
    let mut hasher = Sha1::new();
    hasher.update(text.as_bytes());
    hex(&hasher.finalize())
}

pub(super) struct CacheHit(pub(super) Option<Value>);

pub(super) fn read_cache(file: &Path, now: f64) -> Option<CacheHit> {
    let hit: Value = serde_json::from_str(&fs::read_to_string(file).ok()?).ok()?;
    let lyrics = hit.get("lyrics").cloned().unwrap_or(Value::Null);
    let at = hit.get("at").and_then(Value::as_f64).unwrap_or(0.0);
    if !py::truthy(&lyrics) && now - at >= MISS_RETRY_SECS {
        return None;
    }
    Some(CacheHit((!lyrics.is_null()).then_some(lyrics)))
}

pub(super) fn write_cache(file: &Path, lyrics: Option<&Value>, now: f64) {
    let dir = file.parent().expect("a cache file sits in its folder");
    let written = fs::create_dir_all(dir)
        .and_then(|()| fs::write(file, json!({"lyrics": lyrics, "at": now}).to_string()));
    if let Err(e) = written {
        log::warn!("media: caching lyrics in {}: {e}", file.display());
    }
}

pub(super) fn lyrics_file(
    cache: &Path,
    query: &text::SongQuery,
    length: f64,
    music: Option<f64>,
) -> PathBuf {
    cache.join("lyrics").join(format!(
        "{}.json",
        cache_key(&query.artist, &query.title, length, music)
    ))
}
