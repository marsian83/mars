use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use super::super::unicode;
use super::MS_PER_SECOND;
use super::types::{Line, TimedLine, Word};
use crate::util::py;

const EVEN_MIN_WORDS: usize = 3;

const EVEN_SPREAD_SECS: f64 = 0.002;

const VOCABULARY_MIN_LETTERS: usize = 3;

static CREDIT_CJK: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^\s*[\x{3400}-\x{9fff}][^:：]{0,12}[:：]"));

static CREDIT_LABEL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^\s*(?:[\p{L}\p{N}_&'/.()\-]+\s+){0,3}[\p{L}\p{N}_&'/.()\-]+\s*(?::(?:\s|$)|：)")
});

static BRACKETS: LazyLock<Regex> = LazyLock::new(|| pattern(r"\s*[(\[].*?[)\]]"));

static DASH_TAIL: LazyLock<Regex> = LazyLock::new(|| pattern(r"\s+-\s+.*$"));

static YRC_HEAD: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\[(\d+),(\d+)\]"));

static YRC_WORD: LazyLock<Regex> = LazyLock::new(|| pattern(r"\((\d+),(\d+),-?\d+\)"));

static SPACE_BEFORE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\s+([',.!?;:)\]])"));

static SPACE_AFTER: LazyLock<Regex> = LazyLock::new(|| pattern(r"([(\[¿¡])\s+"));

static PARENTHESES: LazyLock<Regex> = LazyLock::new(|| pattern(r"\([^)]*\)"));

static LRC_STAMP: LazyLock<Regex> = LazyLock::new(|| pattern(r"\[(\d+):(\d+(?:\.\d+)?)\]"));

static LRC_TAG: LazyLock<Regex> = LazyLock::new(|| pattern(r"\[[^\]]*\]"));

pub(super) fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a valid pattern")
}

fn int_or_zero(digits: &str) -> i64 {
    py::int(digits).unwrap_or(0)
}

fn ms_to_secs(digits: &str) -> f64 {
    int_or_zero(digits) as f64 / MS_PER_SECOND
}

#[must_use]
pub(crate) fn song_name(title: &str) -> String {
    let title = BRACKETS.replace_all(title, "");
    let title = DASH_TAIL.replace_all(&title, "");
    unicode::casefold(&title)
        .chars()
        .filter(|c| unicode::alnum(*c))
        .collect()
}

#[must_use]
pub(crate) fn credit(line: &str) -> bool {
    CREDIT_CJK.is_match(line) || CREDIT_LABEL.is_match(line)
}

pub(super) fn line_text(words: &[Word]) -> String {
    let joined: String = words.iter().map(|w| w.text.as_str()).collect();
    py::strip(&joined).to_string()
}

fn yrc_words(stamped: &str) -> Vec<Word> {
    let stamps: Vec<_> = YRC_WORD.captures_iter(stamped).collect();
    let mut words = Vec::new();
    for (i, stamp) in stamps.iter().enumerate() {
        let start = stamp.get(0).expect("a match has its whole").end();
        let end = stamps.get(i + 1).map_or(stamped.len(), |next| {
            next.get(0).expect("a match has its whole").start()
        });
        let text = &stamped[start..end];
        if !text.is_empty() {
            words.push(Word {
                start: ms_to_secs(&stamp[1]),
                duration: ms_to_secs(&stamp[2]),
                text: text.to_string(),
            });
        }
    }
    words
}

#[must_use]
pub(crate) fn parse_yrc(source: &str) -> Vec<TimedLine> {
    let mut lines = Vec::new();
    for raw in py::splitlines(source) {
        let Some(head) = YRC_HEAD.captures(raw) else {
            continue;
        };
        let head_end = head.get(0).expect("a match has its whole").end();
        let words = yrc_words(&raw[head_end..]);
        let text = line_text(&words);
        if !text.is_empty() && !credit(&text) {
            lines.push(TimedLine {
                start: ms_to_secs(&head[1]),
                words,
            });
        }
    }
    lines
}

#[must_use]
pub(crate) fn spread_evenly(words: &[Word]) -> bool {
    if words.len() < EVEN_MIN_WORDS {
        return false;
    }
    let longest = words.iter().map(|w| w.duration).fold(f64::MIN, f64::max);
    let shortest = words.iter().map(|w| w.duration).fold(f64::MAX, f64::min);
    longest - shortest <= EVEN_SPREAD_SECS
}

#[must_use]
pub(crate) fn tidy(line: &str) -> String {
    let line = SPACE_BEFORE.replace_all(line, "$1");
    py::strip(&SPACE_AFTER.replace_all(&line, "$1")).to_string()
}

#[must_use]
pub(crate) fn parse_lrc(source: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for raw in py::splitlines(source) {
        let text = py::strip(&LRC_TAG.replace_all(raw, "")).to_string();
        for stamp in LRC_STAMP.captures_iter(raw) {
            let seconds = py::float(&stamp[2]).unwrap_or(0.0);
            lines.push(Line {
                at: int_or_zero(&stamp[1]) as f64 * 60.0 + seconds,
                text: text.clone(),
            });
        }
    }
    lines.sort_by(|a, b| a.at.total_cmp(&b.at).then_with(|| a.text.cmp(&b.text)));
    lines
}

#[must_use]
pub(crate) fn sung(lines: &[TimedLine]) -> Vec<String> {
    lines
        .iter()
        .map(|line| line_text(&line.words))
        .filter(|text| !text.is_empty())
        .collect()
}

pub(crate) fn vocabulary<'a>(lines: impl IntoIterator<Item = &'a str>) -> HashSet<String> {
    let mut words = HashSet::new();
    for line in lines {
        let line = unicode::nfkd(&PARENTHESES.replace_all(&unicode::casefold(line), ""));
        for word in py::split(&line) {
            let word: String = word.chars().filter(|c| unicode::alnum(*c)).collect();
            if word.chars().count() >= VOCABULARY_MIN_LETTERS {
                words.insert(word);
            }
        }
    }
    words
}
