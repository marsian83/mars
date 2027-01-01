use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::cover::ShownCover;
use super::hidden::HiddenSource;
use super::lyrics::{FoundLyrics, LYRICS_LEAD_SECS, synced_of};
use super::players::{Player, Status, Track};
use super::sponsor::to_video;
use super::text;
use crate::util::py;
use mars_fetch::http::hex;

const TAB_TITLE_CHARS: usize = 18;
const NO_WORDS_LINE: &str = "♪";

pub(super) struct Shown<'a> {
    pub player: &'a Player,
    pub track: &'a Track,
    pub identity: &'a str,
    pub cover: &'a ShownCover,
}

#[must_use]
pub(super) fn now(shown: Option<Shown>, position: Option<f64>, position_ms: i64) -> Value {
    let Some(Shown {
        player,
        track,
        identity,
        cover,
    }) = shown.filter(|s| !s.track.title.is_empty())
    else {
        return json!({"player": null, "status": null, "title": "", "subtitle": "", "bar_label": ""});
    };
    let names = text::display_names(&track.names());
    let cleaned = names.title != track.title;
    let can = &player.can;
    json!({
        "player": player.instance,
        "status": player.status.as_str(),
        "title": names.title,
        "subtitle": names.subtitle,
        "raw_title": track.title,
        "tooltip": if cleaned { Value::from(track.title.clone()) } else { Value::Null },
        "bar_label": text::bar_label(&track.names()),
        "bar_tooltip": bar_tooltip(track, identity),
        "artist": track.artist,
        "album": track.album,
        "identity": identity,
        "length": if track.length > 0.0 { Value::from(track.length) } else { Value::Null },
        "position": position,
        "position_ts": position_ms,
        "rate": i32::from(player.status == Status::Playing),
        "seekable": track.length > 0.0 && position.is_some(),
        "art": cover.file.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "art_url": track.art,
        "accent": {"dark": cover.accent.dark, "light": cover.accent.light},
        "tint": cover.accent.mean,
        "can": {"play": can.play, "pause": can.pause, "next": can.next, "previous": can.previous, "seek": can.seek},
        "hidden": false,
    })
}

#[must_use]
pub(super) fn peeked(mut now: Value, source: &HiddenSource) -> Value {
    let title = if source.title.is_empty() {
        &source.app
    } else {
        &source.title
    };
    let no_controls =
        json!({"play": false, "pause": false, "next": false, "previous": false, "seek": false});
    let fields = [
        ("title", json!(title)),
        ("subtitle", json!(source.app)),
        ("raw_title", json!(title)),
        ("tooltip", Value::Null),
        ("identity", json!(source.app)),
        ("artist", json!("")),
        ("album", json!("")),
        ("length", Value::Null),
        ("position", Value::Null),
        ("position_ts", json!(0)),
        ("rate", json!(0)),
        ("seekable", json!(false)),
        ("art", Value::Null),
        ("art_url", json!("")),
        ("accent", json!({"dark": null, "light": null})),
        ("can", no_controls),
        ("hidden", json!(true)),
    ];
    for (key, value) in fields {
        now[key] = value;
    }
    now
}

fn join_present(parts: &[&str], separator: &str) -> String {
    parts
        .iter()
        .copied()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

#[must_use]
fn bar_tooltip(track: &Track, identity: &str) -> String {
    let second = join_present(&[&track.artist, &track.album], " · ");
    join_present(&[&track.title, &second, identity], "\n")
}

pub(super) struct Tab {
    pub id: String,
    pub identity: String,
    pub on: String,
    pub hidden_of: Option<String>,
}

#[must_use]
pub(super) fn players(tabs: &[Tab], active: &str) -> Vec<Value> {
    tabs.iter()
        .map(|tab| {
            let same_app = tabs.iter().filter(|t| t.identity == tab.identity).count();
            let label = if same_app > 1 && !tab.on.is_empty() {
                text::clip(&tab.on, TAB_TITLE_CHARS)
            } else {
                tab.identity.clone()
            };
            json!({"id": tab.id, "identity": tab.identity, "title": tab.on, "tab": label, "active": tab.id == active, "hidden_of": tab.hidden_of})
        })
        .collect()
}

struct SplitLine {
    original: String,
    translation: Option<String>,
}

fn split_line(words: &str) -> SplitLine {
    let (original, translation) = words.split_once('^').unwrap_or((words, ""));
    let original = py::strip(original);
    let translation = py::strip(translation);
    SplitLine {
        original: if original.is_empty() {
            NO_WORDS_LINE.to_string()
        } else {
            original.to_string()
        },
        translation: (!translation.is_empty()).then(|| translation.to_string()),
    }
}

#[must_use]
pub(super) fn saved_shift(cache: &Path, key: &str, lyrics: &Value) -> Option<f64> {
    let times: Vec<String> = synced_of(lyrics)
        .iter()
        .map(|line| {
            let rounded: f64 = format!("{:.2}", line.at).parse().unwrap_or(line.at);
            py::stringify(&Value::from(rounded))
        })
        .collect();
    let mut hasher = Sha1::new();
    hasher.update(format!("{key}\n[{}]", times.join(", ")).as_bytes());
    let file = cache
        .join("autosync")
        .join(format!("{}.json", hex(&hasher.finalize())));
    let saved: Value = serde_json::from_str(&fs::read_to_string(file).ok()?).ok()?;
    match &saved["shift"] {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => py::float(s),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum LyricsState<'a> {
    None,
    Loading,
    Found(&'a FoundLyrics),
}

fn lyrics_base(key: &str, state: &str, tooltip: &str, shift: f64) -> Value {
    json!({"key": key, "state": state, "source": null, "tooltip": tooltip, "shift": shift,
    "caption": null, "caption_seq": 0, "lead": LYRICS_LEAD_SECS, "plain": null, "lines": []})
}

fn plain_lines(plain: &[Value]) -> Value {
    plain
        .iter()
        .map(|line| {
            let line = line.as_str().unwrap_or("");
            if py::strip(line).is_empty() {
                json!({"text": "", "sub": null})
            } else {
                let split = split_line(line);
                json!({"text": split.original, "sub": split.translation})
            }
        })
        .collect()
}

fn synced_lines(lyrics: &Value, found: &FoundLyrics, offset: f64) -> Value {
    let words = lyrics.get("words").and_then(Value::as_array);
    let clock = |t: f64| to_video(t + offset, &found.cuts);
    let word_json = |word: &Value| {
        let start = word[0].as_f64().unwrap_or(0.0);
        let duration = word[1].as_f64().unwrap_or(0.0);
        json!({"t": clock(start), "end": clock(start + duration), "text": word[2].as_str().unwrap_or("")})
    };
    synced_of(lyrics)
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let split = split_line(&line.text);
            let line_words = words
                .and_then(|w| w.get(i))
                .and_then(Value::as_array)
                .map(|ws| ws.iter().map(word_json).collect::<Vec<_>>());
            json!({"t": clock(line.at), "text": split.original, "sub": split.translation, "words": line_words})
        })
        .collect()
}

#[must_use]
pub(super) fn lyrics_topic(key: &str, state: LyricsState, offset: f64) -> Value {
    let found = match state {
        LyricsState::None => return lyrics_base(key, "none", "Lyrics (L)", offset),
        LyricsState::Loading => return lyrics_base(key, "loading", "Lyrics (L)", offset),
        LyricsState::Found(found) => found,
    };
    let Some(lyrics) = &found.lyrics else {
        return lyrics_base(key, "missing", "Lyrics (L)", offset);
    };
    let (rows, source) = (&lyrics.rows, lyrics.source.name());
    if let Some(plain) = rows.get("plain").and_then(Value::as_array) {
        let tooltip = format!("Lyrics (L) · from {source}, not synced to this version");
        let mut topic = lyrics_base(key, "plain", &tooltip, offset);
        topic["source"] = source.into();
        topic["plain"] = plain_lines(plain);
        return topic;
    }
    let word_by_word = rows
        .get("words")
        .and_then(Value::as_array)
        .is_some_and(|by_line| by_line.iter().any(|words| !words.is_null()));
    let (state, tooltip) = if word_by_word {
        ("words", format!("Lyrics (L) · word by word, from {source}"))
    } else {
        ("synced", format!("Lyrics (L) · from {source}"))
    };
    let mut topic = lyrics_base(key, state, &tooltip, offset);
    topic["source"] = source.into();
    topic["lines"] = synced_lines(rows, found, offset);
    topic
}

#[cfg(test)]
mod bar_goldens {
    use super::*;

    const GOLDENS: &str = include_str!("../../../../goldens/media_bar.jsonl");

    #[test]
    fn bar_title_and_tooltip_against_their_python() {
        let mut n = 0;
        for line in GOLDENS.lines() {
            let c: Value = serde_json::from_str(line).unwrap();
            let i = &c["info"];
            let s = |k: &str| i[k].as_str().unwrap().to_string();
            let info = Track {
                title: s("title"),
                artist: s("artist"),
                album: s("album"),
                length: i["length"].as_f64().unwrap(),
                art: s("art"),
                url: s("url"),
            };
            let status = c["status"].as_str();
            let shown = c["player"] == true
                && !info.title.is_empty()
                && matches!(status, Some("Playing" | "Paused"));
            let got = if shown {
                json!([
                    text::bar_label(&info.names()),
                    status == Some("Playing"),
                    bar_tooltip(&info, c["identity"].as_str().unwrap())
                ])
            } else {
                Value::Null
            };
            assert_eq!(got, c["out"], "{line}");
            n += 1;
        }
        assert_eq!(n, 600);
    }
}
