use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::parse::pattern;

pub(super) const NETEASE_ARTIST_MIN_LETTERS: usize = 2;

const LRCLIB_ARTIST_MIN_LETTERS: usize = 3;

static ARTIST_NAMES: LazyLock<Regex> = LazyLock::new(|| pattern(r"\s*(?:,|;|&|•|\band\b)\s*"));

pub(super) fn fits(length: f64, targets: &[f64], slack: f64) -> bool {
    targets.iter().any(|t| (length - t).abs() <= slack)
}

pub(super) fn nearest_miss(length: f64, targets: &[f64]) -> f64 {
    targets
        .iter()
        .map(|t| (length - t).abs())
        .fold(f64::INFINITY, f64::min)
}

pub(super) struct Wanted {
    pub(super) artist: String,
    pub(super) title: String,
    pub(super) said: String,
    pub(super) targets: Vec<f64>,
}

impl Wanted {
    pub(super) fn lrclib_artists_named(&self, result: &Value) -> usize {
        let artists = result
            .get("artistName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let named: HashSet<&str> = ARTIST_NAMES
            .split(&artists)
            .filter(|n| n.chars().count() > LRCLIB_ARTIST_MIN_LETTERS && self.said.contains(n))
            .collect();
        named.len()
    }

    pub(super) fn length_miss(&self, result: &Value) -> f64 {
        let duration = result
            .get("duration")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        if self.targets.is_empty() {
            0.0
        } else {
            nearest_miss(duration, &self.targets)
        }
    }

    pub(super) fn netease_named(&self, artist: &str) -> bool {
        artist.chars().count() > NETEASE_ARTIST_MIN_LETTERS && self.said.contains(artist)
    }
}
