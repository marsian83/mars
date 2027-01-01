use std::cmp::Reverse;
use std::collections::HashMap;

use mars_fetch::http::{Http, Quoting, quote};
use serde_json::{Value, json};

use super::super::sponsor::Cut;
use super::parse::{credit, parse_lrc, parse_yrc, song_name, spread_evenly, sung, tidy};
use super::rows::{another_version, lines_agree, outlast_song, synced_of, word_rows};
use super::types::{Fail, TimedLine, Timing, Word};
use super::wanted::{NETEASE_ARTIST_MIN_LETTERS, Wanted, fits, nearest_miss};
use super::{LENGTH_SLACK_SECS, MS_PER_SECOND};
use crate::util::py;

const NETEASE: &str = "https://music.163.com/api/";

const VERSION_SLACK_SECS: f64 = 15.0;

const EVEN_LINES_TRUSTED: f64 = 0.25;

const NETEASE_TRIES: usize = 2;

fn get_json(http: &dyn Http, url: &str) -> Result<Value, Fail> {
    let body = http.get(url)?;
    serde_json::from_slice(&body).map_err(|e| Fail(format!("json: {e}")))
}

fn netease(http: &dyn Http, path: &str, query: &[(&str, String)]) -> Result<Value, Fail> {
    let query: Vec<String> = query
        .iter()
        .map(|(k, v)| format!("{}={}", quote(k, Quoting::Form), quote(v, Quoting::Form)))
        .collect();
    get_json(http, &format!("{NETEASE}{path}?{}", query.join("&")))
}

#[derive(Clone, Debug)]
struct Version {
    pub id: i64,
    pub length: f64,
    pub artists: Vec<String>,
}

fn version_of(song: &Value) -> Result<Version, Fail> {
    let id = song
        .get("id")
        .and_then(Value::as_i64)
        .ok_or_else(|| Fail("song without an id".into()))?;
    let length = song.get("duration").and_then(Value::as_f64).unwrap_or(0.0) / MS_PER_SECOND;
    let artists = song
        .get("artists")
        .and_then(Value::as_array)
        .map(|artists| {
            artists
                .iter()
                .map(|a| {
                    a.get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_lowercase()
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Version {
        id,
        length,
        artists,
    })
}

fn netease_versions(http: &dyn Http, artist: &str, title: &str) -> Result<Vec<Version>, Fail> {
    let search = py::strip(&format!("{artist} {title}")).to_string();
    let found = netease(
        http,
        "search/get",
        &[("s", search), ("type", "1".into()), ("limit", "10".into())],
    )?;
    let want = song_name(title);
    let songs = found
        .get("result")
        .filter(|r| py::truthy(r))
        .and_then(|r| r.get("songs"))
        .and_then(Value::as_array);
    songs
        .into_iter()
        .flatten()
        .filter(|song| song_name(song.get("name").and_then(Value::as_str).unwrap_or("")) == want)
        .map(version_of)
        .collect()
}

#[derive(Clone, Debug)]
pub(super) struct SongLines {
    lines: Vec<TimedLine>,
    timing: Timing,
}

impl SongLines {
    fn fit_in(&self, length: f64) -> bool {
        !self.lines.is_empty() && !outlast_song(self.lines.iter().map(|l| l.start), length)
    }
}

struct WordTimed {
    lines: Vec<TimedLine>,
    duration: f64,
    named: bool,
}

pub(super) struct NetEase<'a> {
    pub(super) http: &'a dyn Http,
    pub(super) wanted: &'a Wanted,
    pub(super) lines_by_song: HashMap<i64, SongLines>,
}

impl NetEase<'_> {
    fn song_lines(&mut self, id: i64) -> Result<SongLines, Fail> {
        if let Some(hit) = self.lines_by_song.get(&id) {
            return Ok(hit.clone());
        }
        let found = netease(
            self.http,
            "song/lyric",
            &[
                ("id", id.to_string()),
                ("lv", "1".into()),
                ("yv", "1".into()),
            ],
        )?;
        let lyric = |kind: &str| {
            found
                .get(kind)
                .filter(|v| py::truthy(v))
                .and_then(|v| v.get("lyric"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let lines = parse_yrc(&lyric("yrc"));
        let evens = lines.iter().filter(|l| spread_evenly(&l.words)).count();
        let song = if !lines.is_empty() && evens as f64 <= EVEN_LINES_TRUSTED * lines.len() as f64 {
            SongLines {
                lines,
                timing: Timing::Words,
            }
        } else {
            SongLines {
                lines: lines_only(&lyric("lrc")),
                timing: Timing::LinesOnly,
            }
        };
        self.lines_by_song.insert(id, song.clone());
        Ok(song)
    }

    fn word_timed(&mut self, versions: &[Version]) -> Result<Option<WordTimed>, Fail> {
        let artist = self.wanted.artist.to_lowercase();
        let mut songs: Vec<(bool, &Version)> = versions
            .iter()
            .filter(|v| fits(v.length, &self.wanted.targets, LENGTH_SLACK_SECS))
            .map(|v| {
                let named = v.artists.iter().any(|a| {
                    self.wanted.netease_named(a)
                        || (a.chars().count() > NETEASE_ARTIST_MIN_LETTERS
                            && artist.contains(a.as_str()))
                });
                (named, v)
            })
            .collect();
        songs.sort_by(|(a_named, a), (b_named, b)| {
            b_named
                .cmp(a_named)
                .then(a.id.cmp(&b.id))
                .then(a.length.total_cmp(&b.length))
        });
        for (named, version) in songs.into_iter().take(NETEASE_TRIES) {
            let song = self.song_lines(version.id)?;
            if song.timing == Timing::Words && song.fit_in(version.length) {
                return Ok(Some(WordTimed {
                    lines: song.lines,
                    duration: version.length,
                    named,
                }));
            }
        }
        Ok(None)
    }

    fn by_all_artists<'v>(&self, versions: &'v [Version]) -> Option<&'v Version> {
        let targets = &self.wanted.targets;
        let mut named: Vec<&Version> = versions
            .iter()
            .filter(|v| {
                !targets.is_empty()
                    && !v.artists.is_empty()
                    && v.artists.iter().all(|a| self.wanted.netease_named(a))
                    && fits(v.length, targets, VERSION_SLACK_SECS)
            })
            .collect();
        named.sort_by(|a, b| {
            Reverse(a.artists.len())
                .cmp(&Reverse(b.artists.len()))
                .then(nearest_miss(a.length, targets).total_cmp(&nearest_miss(b.length, targets)))
                .then(a.id.cmp(&b.id))
                .then(a.length.total_cmp(&b.length))
                .then(a.artists.cmp(&b.artists))
        });
        named.first().copied()
    }

    fn other_version(
        &mut self,
        lyrics: Option<&Value>,
        versions: &[Version],
        cuts: &[Cut],
    ) -> Result<Option<Value>, Fail> {
        let lrc = lyrics.map(synced_of).unwrap_or_default();
        if lrc.is_empty() {
            return Ok(None);
        }
        let Some(version) = self.by_all_artists(versions) else {
            return Ok(None);
        };
        let song = self.song_lines(version.id)?;
        if lines_agree(&lrc, &song.lines, cuts) || !another_version(&lrc, &song.lines) {
            return Ok(None);
        }
        let rows = self.rows_fitting_track(version, &song);
        log::info!(
            "lyrics: LRCLIB's sync is another version than {}'s; NetEase's shown {}",
            version.artists.join(" & "),
            if rows.is_some() { "synced" } else { "plain" }
        );
        Ok(Some(
            rows.unwrap_or_else(|| json!({"plain": sung(&song.lines)})),
        ))
    }

    fn rows_fitting_track(&self, version: &Version, song: &SongLines) -> Option<Value> {
        let fit = fits(version.length, &self.wanted.targets, LENGTH_SLACK_SECS)
            && song.fit_in(version.length);
        fit.then(|| word_rows(&song.lines, version.length, &[], song.timing))
    }

    fn line_timed(&mut self, versions: &[Version]) -> Result<Option<Value>, Fail> {
        let Some(version) = self.by_all_artists(versions) else {
            return Ok(None);
        };
        let song = self.song_lines(version.id)?;
        Ok(self.rows_fitting_track(version, &song))
    }

    pub(super) fn better_lyrics(
        &mut self,
        lyrics: Option<&Value>,
        cuts: &[Cut],
    ) -> Result<Option<Value>, Fail> {
        let versions = netease_versions(self.http, &self.wanted.artist, &self.wanted.title)?;
        if let Some(other) = self.other_version(lyrics, &versions, cuts)? {
            return Ok(Some(other));
        }
        if let Some(found) = self.word_timed(&versions)?
            && let Some(with_words) = with_words(lyrics, &found, cuts)
        {
            return Ok(Some(with_words));
        }
        if lyrics.is_some_and(|l| l.get("synced").is_some()) {
            return Ok(None);
        }
        self.line_timed(&versions)
    }
}

fn lines_only(lrc: &str) -> Vec<TimedLine> {
    parse_lrc(lrc)
        .into_iter()
        .filter(|l| !l.text.is_empty() && !credit(&l.text))
        .map(|l| TimedLine {
            start: l.at,
            words: vec![Word {
                start: l.at,
                duration: 0.0,
                text: tidy(&l.text),
            }],
        })
        .collect()
}

fn with_words(lyrics: Option<&Value>, found: &WordTimed, cuts: &[Cut]) -> Option<Value> {
    let lrc = lyrics.map(synced_of).unwrap_or_default();
    let trusted = if lrc.is_empty() {
        found.named
    } else {
        lines_agree(&lrc, &found.lines, cuts)
    };
    trusted.then(|| word_rows(&found.lines, found.duration, &lrc, Timing::Words))
}
