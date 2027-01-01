use std::collections::HashMap;

use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use super::super::look::{self, int, text};
use super::super::markup;
use super::FIND_MOST;
use crate::util::date_words;
use crate::util::phone_number::GLYPH_CALL;
use crate::util::py;

const KIND_GLYPHS: [(&str, &str); 12] = [
    ("image", "\u{F02E9}"),
    ("video", "\u{F0567}"),
    ("voice", "\u{F036C}"),
    ("audio", "\u{F0387}"),
    ("document", "\u{F0219}"),
    ("sticker", "\u{F0785}"),
    ("location", "\u{F034E}"),
    ("contact", "\u{F0004}"),
    ("poll", "\u{F0756}"),
    ("call", GLYPH_CALL),
    ("deleted", "\u{F073A}"),
    ("once", "\u{F0209}"),
];

fn found_when(t: i64, now: i64, tz: &TimeZone) -> String {
    format!(
        "{} {}",
        look::day_name(t, now, tz),
        look::fmt(t, tz, date_words::time())
    )
}

fn who_said(m: &Map<String, Value>) -> String {
    if py::truthy_opt(m.get("me")) {
        "You: ".into()
    } else if !text(m, "name").is_empty() {
        format!("{}: ", text(m, "name"))
    } else {
        String::new()
    }
}

pub(super) fn found_rows(answer: &Value, query: &str, now: i64, tz: &TimeZone) -> Value {
    let rows: Vec<Value> = answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pair| pair.get(1)?.as_object())
        .map(|m| {
            let ts = int(m.get("ts"));
            let words = format!(
                "{}{}",
                markup::escape(&who_said(m)),
                markup::excerpt(text(m, "text"), query)
            );
            json!({"id": text(m, "id"), "ts": ts, "when": found_when(ts, now, tz),
                   "words": markup::with_spaces_kept(&words)})
        })
        .collect();
    let said = match rows.len() {
        0 => "Nothing found".to_string(),
        n if n >= FIND_MOST as usize => format!("{n}+ found"),
        n => format!("{n} found"),
    };
    json!({"rows": rows, "said": said})
}

fn kind_glyph(kind: &str) -> String {
    KIND_GLYPHS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or(String::new(), |(_, glyph)| format!("{glyph} "))
}

pub(super) fn starred_rows(
    service: &str,
    answer: &Value,
    names: &HashMap<String, String>,
    now: i64,
    tz: &TimeZone,
) -> Vec<Value> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pair| Some((pair.get(0)?.as_str()?, pair.get(1)?.as_object()?)))
        .map(|(chat, m)| {
            let ts = int(m.get("ts"));
            let chat_name = names
                .get(chat)
                .cloned()
                .unwrap_or_else(|| chat.split('@').next().unwrap_or("").to_string());
            let said = format!(
                "{}{}{}",
                who_said(m),
                kind_glyph(text(m, "kind")),
                py::split(text(m, "text")).join(" ")
            );
            json!({"service": service, "chat": chat, "chat_name": chat_name, "id": text(m, "id"),
                   "ts": ts, "when": found_when(ts, now, tz),
                   "words": markup::with_spaces_kept(&markup::escape(&said))})
        })
        .collect()
}
