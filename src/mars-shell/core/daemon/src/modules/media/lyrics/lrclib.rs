use std::cmp::Reverse;
use std::sync::LazyLock;

use mars_fetch::http::{Http, HttpErr, Quoting, quote};
use regex::Regex;
use serde_json::{Value, json};

use super::LENGTH_SLACK_SECS;
use super::parse::{parse_lrc, pattern};
use super::types::Fail;
use super::wanted::{Wanted, fits};
use crate::util::py;

const LRCLIB: &str = "https://lrclib.net/api/";

static FIRST_ARTIST: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)\s*,\s*|\s+(?:x|y|&|and|feat\.?|ft\.?)\s+"));

fn lrclib(http: &dyn Http, query: &[(&str, &str)]) -> Result<Vec<Value>, Fail> {
    let query: Vec<String> = query
        .iter()
        .map(|(k, v)| format!("{k}={}", quote(v, Quoting::Path)))
        .collect();
    match http.get(&format!("{LRCLIB}search?{}", query.join("&"))) {
        Ok(body) => match serde_json::from_slice(&body) {
            Ok(Value::Array(results)) => Ok(results),
            Ok(_) => Ok(Vec::new()),
            Err(e) => Err(Fail(format!("json: {e}"))),
        },
        Err(HttpErr::Status(404)) => Ok(Vec::new()),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn search_lrclib(http: &dyn Http, wanted: &Wanted) -> Result<Vec<Value>, Fail> {
    let (artist, title) = (wanted.artist.as_str(), wanted.title.as_str());
    let mut results = if artist.is_empty() {
        Vec::new()
    } else {
        lrclib(http, &[("track_name", title), ("artist_name", artist)])?
    };
    if results.is_empty() && !artist.is_empty() {
        let first = FIRST_ARTIST.split(artist).next().unwrap_or("");
        if first != artist {
            results = lrclib(http, &[("track_name", title), ("artist_name", first)])?;
        }
    }
    if results.is_empty() {
        let everything = py::strip(&format!("{artist} {title}")).to_string();
        results = lrclib(http, &[("q", &everything)])?;
    }
    if results.is_empty() && !artist.is_empty() {
        results = lrclib(http, &[("track_name", title)])?
            .into_iter()
            .filter(|r| {
                let duration = r.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
                fits(duration, &wanted.targets, LENGTH_SLACK_SECS)
                    || wanted.lrclib_artists_named(r) > 0
            })
            .collect();
    }
    Ok(results)
}

pub(super) fn lrclib_lyrics(wanted: &Wanted, results: &[Value]) -> Option<Value> {
    let mut synced: Vec<&Value> = results
        .iter()
        .filter(|r| {
            r.get("syncedLyrics").is_some_and(py::truthy)
                && wanted.length_miss(r) <= LENGTH_SLACK_SECS
        })
        .collect();
    synced.sort_by(|a, b| {
        wanted
            .lrclib_artists_named(b)
            .cmp(&wanted.lrclib_artists_named(a))
            .then(wanted.length_miss(a).total_cmp(&wanted.length_miss(b)))
    });
    if let Some(best) = synced.first() {
        let lines: Vec<Value> = parse_lrc(best["syncedLyrics"].as_str().unwrap_or(""))
            .into_iter()
            .map(|l| json!([l.at, l.text]))
            .collect();
        let duration = best
            .get("duration")
            .filter(|d| py::truthy(d))
            .cloned()
            .unwrap_or(json!(0));
        return Some(json!({"synced": lines, "duration": duration}));
    }
    let mut by_named: Vec<&Value> = results.iter().collect();
    by_named.sort_by_key(|r| Reverse(wanted.lrclib_artists_named(r)));
    let plain = by_named
        .iter()
        .find(|r| r.get("plainLyrics").is_some_and(py::truthy))
        .and_then(|r| r["plainLyrics"].as_str())
        .unwrap_or("");
    let plain = py::strip(plain);
    (!plain.is_empty()).then(|| json!({"plain": py::splitlines(plain)}))
}
