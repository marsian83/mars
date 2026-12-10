use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use super::look::{int, text};
use super::markup;
use crate::util::{age, py};

mod document;
mod link;
mod poll;
mod reactions;
mod stamp;

use document::document_fields;
pub(super) use document::file_glyph;
use link::link_fields;
pub(super) use link::linkable;
use poll::{asks, total, voter_faces};
use reactions::reaction_pills;
pub(super) use stamp::{FAILED, SENDING, moment};
use stamp::{stamp, ticks};

const HUES: u32 = 8;
const EDIT_FOR_SECONDS: i64 = 15 * 60;
const DELETE_FOR_SECONDS: i64 = 2 * 86_400;
const PICTURES: [&str; 3] = ["image", "video", "sticker"];

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

pub(super) fn hue(person: &str) -> u32 {
    crc32(person.as_bytes()) % HUES
}

fn whole(m: &Map<String, Value>, key: &str) -> u64 {
    u64::try_from(int(m.get(key))).unwrap_or(0)
}

fn strings(m: &Map<String, Value>, key: &str) -> Vec<String> {
    m.get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| item.as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn labelled(label: &str, caption: &str) -> String {
    if caption.trim().is_empty() {
        label.to_string()
    } else {
        format!("{label}: {caption}")
    }
}

pub(super) fn after_label(words: &str) -> &str {
    words.split_once(": ").map_or("", |(_, said)| said)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Card {
    Picture,
    Poll,
    Place,
    Contact,
    Document,
    Link,
    Played,
    Words,
}

fn card_of(m: &Map<String, Value>) -> Card {
    let kind = text(m, "kind");
    let kind = if kind.is_empty() { "text" } else { kind };
    let has = |key: &str| py::truthy_opt(m.get(key));
    match kind {
        _ if PICTURES.contains(&kind) => Card::Picture,
        "poll" if has("options") => Card::Poll,
        "location" if has("latitude") || has("longitude") || has("title") => Card::Place,
        "contact" if has("people") || has("title") => Card::Contact,
        "document" => Card::Document,
        "text" if has("title") => Card::Link,
        "voice" | "audio" => Card::Played,
        _ => Card::Words,
    }
}

fn words_shown(m: &Map<String, Value>, card: Card) -> String {
    let words = text(m, "text");
    match card {
        Card::Picture => after_label(words).to_string(),
        Card::Document => {
            let said = after_label(words);
            if said == text(m, "title") {
                String::new()
            } else {
                said.to_string()
            }
        }
        Card::Played if whole(m, "seconds") > 0 => age::clock(int(m.get("seconds"))),
        Card::Poll | Card::Place | Card::Contact | Card::Played => String::new(),
        Card::Link | Card::Words => words.to_string(),
    }
}

fn contacts(m: &Map<String, Value>) -> Vec<Value> {
    let mut people = strings(m, "people");
    if people.is_empty() {
        people.push(format!("{}\t\t", text(m, "title")));
    }
    people
        .iter()
        .map(|person| {
            let mut parts = person.split('\t');
            let mut part = || parts.next().unwrap_or("").to_string();
            json!({"name": part(), "number": part(), "chat": part()})
        })
        .collect()
}

fn place_fields(m: &Map<String, Value>, out: &mut Map<String, Value>) {
    let (latitude, longitude) = (
        py::number(m.get("latitude"), 0.0),
        py::number(m.get("longitude"), 0.0),
    );
    let somewhere = latitude != 0.0 || longitude != 0.0;
    if somewhere && !py::truthy_opt(m.get("description")) {
        out.insert(
            "place_line".into(),
            format!("{latitude:.5}, {longitude:.5}").into(),
        );
    }
}

fn picture_fields(m: &Map<String, Value>, tz: &TimeZone, out: &mut Map<String, Value>) {
    let kind = text(m, "kind");
    if kind == "sticker" {
        return;
    }
    out.insert("moment".into(), moment(int(m.get("ts")), tz).into());
    out.insert("caption".into(), after_label(text(m, "text")).into());
    if kind != "video" || py::truthy_opt(m.get("gif")) {
        return;
    }
    if py::truthy_opt(m.get("seconds")) {
        out.insert("video_seconds".into(), whole(m, "seconds").into());
    }
    if !py::truthy_opt(m.get("media")) && py::truthy_opt(m.get("size")) {
        out.insert("video_size".into(), whole(m, "size").into());
    }
}

fn card_fields(m: &Map<String, Value>, card: Card, tz: &TimeZone, out: &mut Map<String, Value>) {
    match card {
        Card::Picture => picture_fields(m, tz, out),
        Card::Poll => {
            let options = m
                .get("options")
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            out.insert(
                "asks".into(),
                asks(int(m.get("selectable")), options).into(),
            );
            out.insert("total".into(), total(m).into());
            out.insert("voter_faces".into(), voter_faces(m).into());
        }
        Card::Place => place_fields(m, out),
        Card::Contact => {
            out.insert("contacts".into(), contacts(m).into());
        }
        Card::Document => document_fields(m, out),
        Card::Link => link_fields(m, out),
        Card::Played | Card::Words => {}
    }
}

fn sender_fields(m: &Map<String, Value>, out: &mut Map<String, Value>) {
    let sender = text(m, "sender");
    let name = Some(text(m, "name"))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| sender.split('@').next().unwrap_or(""));
    out.insert("who".into(), name.into());
    out.insert("hue".into(), hue(sender).into());
}

fn mine_fields(m: &Map<String, Value>, out: &mut Map<String, Value>) {
    let ts = int(m.get("ts"));
    out.insert("ticks".into(), ticks(int(m.get("status"))).into());
    out.insert("edit_until".into(), (ts + EDIT_FOR_SECONDS).into());
    out.insert("delete_until".into(), (ts + DELETE_FOR_SECONDS).into());
}

fn words_fields(m: &Map<String, Value>, card: Card, mine: bool, out: &mut Map<String, Value>) {
    let words = words_shown(m, card);
    let rich = if words.is_empty() {
        String::new()
    } else {
        markup::message_rich(&words, m)
    };
    out.insert("rich".into(), rich.into());
    if card == Card::Played {
        out.insert("length_seconds".into(), whole(m, "seconds").into());
        return;
    }
    let is_text = matches!(text(m, "kind"), "" | "text");
    if is_text && markup::big(&words) {
        out.insert("big".into(), true.into());
    }
    if let Some(code) = Some(&words)
        .filter(|w| is_text && !mine && !w.is_empty())
        .and_then(|w| markup::one_time_code(w))
    {
        out.insert("code".into(), code.into());
    }
}

pub(super) fn shown_fields(
    m: &Map<String, Value>,
    group: bool,
    tz: &TimeZone,
) -> Map<String, Value> {
    let mut out = Map::new();
    if text(m, "kind") == "notice" {
        return out;
    }
    let mine = py::truthy_opt(m.get("me"));
    let card = card_of(m);
    out.insert("stamp".into(), stamp(m, tz).into());
    if mine {
        mine_fields(m, &mut out);
    } else if group {
        sender_fields(m, &mut out);
    }
    words_fields(m, card, mine, &mut out);
    card_fields(m, card, tz, &mut out);
    if py::truthy_opt(m.get("reactions")) {
        out.insert("reaction_pills".into(), reaction_pills(m).into());
    }
    out
}

#[cfg(test)]
mod goldens;
