use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use super::super::sponsor::{Cut, to_video};
use super::super::unicode;
use super::SUNG_PAST_END_SECS;
use super::parse::{line_text, pattern, spread_evenly, sung, vocabulary};
use super::types::{Line, Lyrics, TimedLine, Timing, Word};
use crate::util::py;

const LINES_AGREE_SECS: f64 = 0.75;

const VERSION_MISSING: f64 = 0.4;

const VERSION_SHARED: f64 = 0.3;

const BREAK_SECS: f64 = 6.0;

static SPACES: LazyLock<Regex> = LazyLock::new(|| pattern(r"\s+"));

#[must_use]
pub(crate) fn another_version(lrc: &[Line], theirs: &[TimedLine]) -> bool {
    let ours = vocabulary(lrc.iter().map(|l| l.text.as_str()));
    let sung = sung(theirs);
    let words = vocabulary(sung.iter().map(String::as_str));
    if ours.is_empty() || words.is_empty() {
        return false;
    }
    let shared = words.intersection(&ours).count() as f64 / words.len() as f64;
    shared >= VERSION_SHARED && 1.0 - shared >= VERSION_MISSING
}

fn median_gap(timed: &[TimedLine], times: &[f64], place: impl Fn(f64) -> f64) -> f64 {
    let mut gaps: Vec<f64> = timed
        .iter()
        .map(|line| {
            times
                .iter()
                .map(|t| (place(line.start) - t).abs())
                .fold(f64::INFINITY, f64::min)
        })
        .collect();
    gaps.sort_by(f64::total_cmp);
    gaps[gaps.len() / 2]
}

#[must_use]
pub(crate) fn lines_agree(lrc: &[Line], timed: &[TimedLine], cuts: &[Cut]) -> bool {
    let times: Vec<f64> = lrc
        .iter()
        .filter(|l| !l.text.is_empty())
        .map(|l| l.at)
        .collect();
    if times.is_empty() || timed.is_empty() {
        return false;
    }
    median_gap(timed, &times, |t| t) <= LINES_AGREE_SECS
        || (!cuts.is_empty()
            && median_gap(timed, &times, |t| to_video(t, cuts)) <= LINES_AGREE_SECS)
}

#[must_use]
pub(crate) fn squash(line: &str) -> String {
    SPACES
        .replace_all(&unicode::casefold(line), "")
        .into_owned()
}

#[must_use]
fn respace(words: &[Word], line: &str) -> Vec<Word> {
    let chars: Vec<char> = line.chars().collect();
    let mut spaced = Vec::new();
    let mut from = 0;
    for word in words {
        let mut to = from;
        let mut letters = squash(&word.text).chars().count();
        while to < chars.len() && letters > 0 {
            if !unicode::space(chars[to]) {
                letters -= 1;
            }
            to += 1;
        }
        while to < chars.len() && unicode::space(chars[to]) {
            to += 1;
        }
        spaced.push(Word {
            text: chars[from..to].iter().collect(),
            ..word.clone()
        });
        from = to;
    }
    spaced
}

fn words_json(words: &[Word]) -> Value {
    Value::Array(
        words
            .iter()
            .map(|w| json!([w.start, w.duration, w.text]))
            .collect(),
    )
}

#[must_use]
pub(crate) fn word_rows(timed: &[TimedLine], duration: f64, lrc: &[Line], timing: Timing) -> Value {
    let mut synced = Vec::new();
    let mut words = Vec::new();
    for (n, line) in timed.iter().enumerate() {
        let mut line_words = &line.words;
        let respaced;
        let mut text = line_text(line_words);
        if let Some(same) = lrc.iter().find(|l| squash(&l.text) == squash(&text)) {
            let spaced = py::strip(&same.text).to_string();
            respaced = respace(line_words, &spaced);
            line_words = &respaced;
            text = spaced;
        }
        synced.push(json!([line.start, text]));
        words.push(if timing == Timing::Words && !spread_evenly(line_words) {
            words_json(line_words)
        } else {
            Value::Null
        });
        let end = line_words
            .iter()
            .map(|w| w.start + w.duration)
            .fold(f64::MIN, f64::max);
        let next_start = timed.get(n + 1).map(|next| next.start);
        if timing == Timing::Words && next_start.is_some_and(|next| next - end >= BREAK_SECS) {
            synced.push(json!([end, ""]));
            words.push(Value::Null);
        }
    }
    json!({"synced": synced, "words": words, "duration": duration})
}

#[must_use]
pub(super) fn outlast_song(starts: impl IntoIterator<Item = f64>, duration: f64) -> bool {
    duration > 0.0
        && starts
            .into_iter()
            .any(|start| start > duration + SUNG_PAST_END_SECS)
}

#[must_use]
pub(super) fn mistimed(lyrics: &Value) -> bool {
    let duration = lyrics
        .get("duration")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let sung = synced_of(lyrics)
        .into_iter()
        .filter(|line| !line.text.is_empty());
    outlast_song(sung.map(|line| line.at), duration)
}

#[must_use]
pub(super) fn words_only(lyrics: &Lyrics) -> Lyrics {
    let sung: Vec<String> = synced_of(&lyrics.rows)
        .into_iter()
        .map(|line| line.text)
        .filter(|text| !text.is_empty())
        .collect();
    Lyrics {
        rows: json!({"plain": sung}),
        source: lyrics.source,
    }
}

#[must_use]
pub(crate) fn synced_of(lyrics: &Value) -> Vec<Line> {
    let Some(lines) = lyrics.get("synced").and_then(Value::as_array) else {
        return Vec::new();
    };
    lines
        .iter()
        .map(|l| Line {
            at: l[0].as_f64().unwrap_or(0.0),
            text: l[1].as_str().unwrap_or("").to_string(),
        })
        .collect()
}
