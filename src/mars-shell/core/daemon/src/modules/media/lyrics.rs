use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use mars_fetch::http::Http;
use serde_json::Value;

use super::shelf;
use super::sponsor::{self, Cut, music_length};
use super::text;
use crate::util::py;

mod cache;
mod lrclib;
mod netease;
mod parse;
mod rows;
mod types;
mod wanted;

use cache::{CacheHit, lyrics_file, read_cache, write_cache};
use lrclib::{lrclib_lyrics, search_lrclib};
use netease::NetEase;
#[cfg(test)]
pub(super) use parse::vocabulary;
#[cfg(test)]
pub(super) use parse::{credit, parse_lrc, parse_yrc, song_name, spread_evenly, sung, tidy};
pub(super) use rows::synced_of;
#[cfg(test)]
pub(super) use rows::{another_version, lines_agree, squash, word_rows};
use rows::{mistimed, words_only};
use types::Fail;
pub(super) use types::{FoundLyrics, Lyrics, LyricsSource, Track};
#[cfg(test)]
pub(super) use types::{Line, TimedLine, Timing, Word};
use wanted::Wanted;

pub(super) const LYRICS_LEAD_SECS: f64 = 0.25;

const LENGTH_SLACK_SECS: f64 = 4.0;

const MS_PER_SECOND: f64 = 1000.0;

const INTRO_STARTS_WITHIN_SECS: f64 = 1.0;

const SUNG_BEFORE_INTRO_END_SECS: f64 = 0.5;

const SUNG_INSIDE_CUT_SECS: f64 = 0.5;

const SUNG_PAST_END_SECS: f64 = 1.0;

struct Lookup<'a> {
    http: &'a dyn Http,
    now: f64,
    music: Option<f64>,
    cuts: &'a [Cut],
}

fn fetch_lyrics(
    lookup: &Lookup,
    track: &Track,
    query: text::SongQuery,
    cached: &Path,
) -> Option<Lyrics> {
    let mistimed_words = match read_cache(cached, lookup.now) {
        Some(CacheHit(Some(lyrics))) if mistimed(&lyrics.rows) => Some(words_only(&lyrics)),
        Some(CacheHit(lyrics)) => return lyrics,
        None => None,
    };
    let text::SongQuery { artist, title } = query;
    let wanted = Wanted {
        said: format!("{} {}", track.names.title, track.names.artist).to_lowercase(),
        targets: [Some(track.length), lookup.music]
            .into_iter()
            .flatten()
            .filter(|t| *t != 0.0)
            .collect(),
        artist,
        title,
    };
    let results = match search_lrclib(lookup.http, &wanted) {
        Ok(results) => results,
        Err(Fail(e)) => {
            log::info!("lyrics lookup failed: {e}");
            return mistimed_words;
        }
    };
    let lyrics = lrclib_lyrics(&wanted, &results).map(|rows| Lyrics {
        rows,
        source: LyricsSource::Lrclib,
    });
    let mut netease = NetEase {
        http: lookup.http,
        wanted: &wanted,
        lines_by_song: HashMap::new(),
    };
    let lrclib_rows = lyrics.as_ref().map(|l| &l.rows);
    let lyrics = match netease.better_lyrics(lrclib_rows, lookup.cuts) {
        Ok(Some(rows)) => Some(Lyrics {
            rows,
            source: LyricsSource::NetEase,
        }),
        Ok(None) => lyrics,
        Err(Fail(e)) => {
            log::info!("word timings lookup failed: {e}");
            return lyrics;
        }
    };
    write_cache(cached, lyrics.as_ref(), lookup.now);
    lyrics
}

#[must_use]
pub(super) fn timed_to_video(lyrics: &Value, length: f64, cuts: &[Cut]) -> bool {
    let Some(first_cut) = cuts.first() else {
        return true;
    };
    let sung: Vec<f64> = synced_of(lyrics)
        .into_iter()
        .filter(|l| !l.text.is_empty())
        .map(|l| l.at)
        .collect();
    let (Some(first_sung), Some(last_sung)) = (sung.first(), sung.last()) else {
        return true;
    };
    let intro_end = if first_cut.start <= INTRO_STARTS_WITHIN_SECS {
        first_cut.end
    } else {
        0.0
    };
    let duration = lyrics
        .get("duration")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let music = music_length(length, cuts);
    let is_music_length = (duration - music).abs() <= LENGTH_SLACK_SECS
        && LENGTH_SLACK_SECS < (duration - length).abs();
    *first_sung >= intro_end - SUNG_BEFORE_INTRO_END_SECS
        && *last_sung <= length + SUNG_PAST_END_SECS
        && !is_music_length
        && !sung_inside_a_cut(&sung, cuts)
}

fn sung_inside_a_cut(sung: &[f64], cuts: &[Cut]) -> bool {
    sung.iter().any(|&t| {
        cuts.iter()
            .any(|c| c.start + SUNG_INSIDE_CUT_SECS < t && t < c.end - SUNG_INSIDE_CUT_SECS)
    })
}

pub(super) fn find_lyrics(http: &dyn Http, cache: &Path, track: &Track, now: f64) -> FoundLyrics {
    let mut cuts = sponsor::non_music(http, cache, track.names.url, now);
    let music = (!cuts.is_empty()).then(|| music_length(track.length, &cuts));
    let query = text::lyrics_query(&track.names);
    let cached = (!query.title.is_empty()).then(|| lyrics_file(cache, &query, track.length, music));
    let lookup = Lookup {
        http,
        now,
        music,
        cuts: &cuts,
    };
    let lyrics = cached
        .as_deref()
        .and_then(|file| fetch_lyrics(&lookup, track, query, file));
    let played: Vec<PathBuf> = cached
        .into_iter()
        .chain(sponsor::cache_file(cache, track.names.url))
        .collect();
    shelf::played(cache, &played, track.length, now);
    let timed_to_this_video = lyrics.as_ref().is_none_or(|l| {
        l.rows.get("synced").is_none() || timed_to_video(&l.rows, track.length, &cuts)
    });
    if timed_to_this_video {
        cuts.clear();
    }
    FoundLyrics { lyrics, cuts }
}

#[must_use]
pub(super) fn lyrics_key(title: &str, url: &str, length: f64) -> String {
    format!("{title}\n{url}\n{}", py::round(length))
}

#[must_use]
pub(super) fn load_offset(file: &Path, key: &str) -> Option<f64> {
    let saved: Value = serde_json::from_str(&fs::read_to_string(file).ok()?).ok()?;
    if saved.get("key").and_then(Value::as_str) != Some(key) {
        return None;
    }
    match &saved["offset"] {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => py::float(s),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        _ => None,
    }
}
