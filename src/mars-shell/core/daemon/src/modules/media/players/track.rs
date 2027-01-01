#[cfg(test)]
use serde_json::json;
use serde_json::{Map, Value};

use super::super::text;
use super::MICROS_PER_SECOND;
use crate::util::py;
use crate::util::shown_text::visible_words;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub length: f64,
    pub art: String,
    pub url: String,
}

impl Track {
    #[must_use]
    pub(crate) fn key(&self) -> String {
        format!("{}\n{}", self.title, self.url)
    }

    #[must_use]
    pub(crate) fn names(&self) -> text::Names<'_> {
        text::Names {
            title: &self.title,
            artist: &self.artist,
            album: &self.album,
            url: &self.url,
        }
    }

    #[cfg(test)]
    pub(crate) fn json(&self) -> Value {
        json!({"title": self.title, "artist": self.artist, "album": self.album, "length": self.length, "art": self.art, "url": self.url})
    }
}

pub(super) fn str_of(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => py::stringify(other),
    }
}

pub(super) fn is_truthy(value: Option<&Value>) -> bool {
    value.is_some_and(py::truthy)
}

fn length_secs(value: Option<&Value>) -> f64 {
    let micros = match value.filter(|v| py::truthy(v)) {
        Some(Value::Number(n)) => n
            .as_i64()
            .map(|i| i as f64)
            .or_else(|| n.as_f64().map(f64::trunc))
            .unwrap_or(0.0),
        Some(Value::String(s)) => py::int(s).map_or(0.0, |i| i as f64),
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        _ => 0.0,
    };
    micros / MICROS_PER_SECOND
}

#[must_use]
pub(crate) fn track(meta: &Map<String, Value>) -> Track {
    let artist = match meta.get("xesam:artist").filter(|v| py::truthy(v)) {
        Some(Value::Array(names)) => names
            .iter()
            .map(|x| str_of(Some(x)))
            .collect::<Vec<_>>()
            .join(", "),
        Some(v) => str_of(Some(v)),
        None => String::new(),
    };
    let or_empty = |k: &str| {
        if is_truthy(meta.get(k)) {
            str_of(meta.get(k))
        } else {
            String::new()
        }
    };
    let url = or_empty("xesam:url");
    let mut title = visible_words(&or_empty("xesam:title"));
    if title.is_empty() && !url.is_empty() {
        title = text::url_file_name(&url);
    }
    Track {
        title,
        artist: visible_words(&artist),
        album: visible_words(&or_empty("xesam:album")),
        length: length_secs(meta.get("mpris:length")),
        art: or_empty("mpris:artUrl"),
        url,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_line_breaks_become_one_line() {
        let meta = json!({
            "xesam:title": "First line\n\nSecond line\n\n https://example.com/a",
            "xesam:artist": ["Alice\nBob", "Charlie"],
            "xesam:album": "\nAn\r\nalbum\n",
        });
        let named = track(meta.as_object().unwrap());
        assert_eq!(named.title, "First line Second line https://example.com/a");
        assert_eq!(named.artist, "Alice Bob, Charlie");
        assert_eq!(named.album, "An album");
    }

    #[test]
    fn a_title_of_only_line_breaks_falls_back_to_the_file_name() {
        let meta = json!({"xesam:title": "\n\n", "xesam:url": "file:///music/Song.flac"});
        assert_eq!(track(meta.as_object().unwrap()).title, "Song.flac");
    }
}
