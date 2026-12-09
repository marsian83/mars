use std::fs;

use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use super::look::{self, int, text};
use super::markup;
use crate::util::{age, py};

pub(super) const SENDING: i64 = 0;
const DELIVERED: i64 = 2;
const READ: i64 = 3;
pub(super) const FAILED: i64 = 9;
const HUES: u32 = 8;
const EDIT_FOR_SECONDS: i64 = 15 * 60;
const DELETE_FOR_SECONDS: i64 = 2 * 86_400;
const GLYPH_SEEN: &str = "\u{F06D0}";
const PICTURES: [&str; 3] = ["image", "video", "sticker"];
const WIDE_LINK_RATIO: f64 = 1.3;
const MIME_DIR: &str = "/usr/share/mime";
const MOMENT: &str = "%-d %b %Y, %H:%M";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DocKind {
    Pdf,
    Sheet,
    Slides,
    Archive,
    Text,
    File,
}

impl DocKind {
    fn name(self) -> &'static str {
        match self {
            DocKind::Pdf => "pdf",
            DocKind::Sheet => "sheet",
            DocKind::Slides => "slides",
            DocKind::Archive => "archive",
            DocKind::Text => "text",
            DocKind::File => "file",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            DocKind::Pdf => "\u{F0226}",
            DocKind::Sheet => "\u{F021B}",
            DocKind::Slides => "\u{F0227}",
            DocKind::Archive => "\u{F05C4}",
            DocKind::Text => "\u{F0219}",
            DocKind::File => "\u{F0214}",
        }
    }
}

fn counted(views: &Value) -> String {
    let Some(n) = views.as_i64() else {
        return py::stringify(views);
    };
    for (size, unit) in [(1_000_000, "M"), (1_000, "K")] {
        if n >= size {
            let short = if n < size * 10 {
                let one_place = format!("{:.1}", n as f64 / size as f64);
                one_place
                    .strip_suffix(".0")
                    .map_or(one_place.clone(), str::to_string)
            } else {
                (n / size).to_string()
            };
            return format!("{short}{unit}");
        }
    }
    n.to_string()
}

pub(super) fn asks(selectable: i64, options: usize) -> String {
    let options = i64::try_from(options).unwrap_or(i64::MAX);
    if selectable == 1 {
        "Choose one".into()
    } else if selectable <= 0 || selectable >= options {
        "Choose one or more".into()
    } else {
        format!("Choose up to {selectable}")
    }
}

fn total(m: &Map<String, Value>) -> String {
    let votes: i64 = m
        .get("votes")
        .and_then(Value::as_array)
        .map_or(0, |votes| votes.iter().map(|v| int(Some(v))).sum());
    match votes {
        0 => "No votes yet".into(),
        1 => "1 vote".into(),
        n => format!("{n} votes"),
    }
}

fn voter_faces(m: &Map<String, Value>) -> Vec<Value> {
    m.get("voters")
        .and_then(Value::as_array)
        .map(|options| {
            options
                .iter()
                .map(|voters| look::faces(Some(voters)).into())
                .collect()
        })
        .unwrap_or_default()
}

fn scheme_ends(url: &str) -> Option<usize> {
    let colon = url.find(':')?;
    let scheme = &url[..colon];
    let valid = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    valid.then_some(colon + 1)
}

pub(super) fn site(url: &str) -> String {
    let whole = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    let after_scheme = scheme_ends(&whole).map_or(whole.as_str(), |at| &whole[at..]);
    let Some(rest) = after_scheme.strip_prefix("//") else {
        return String::new();
    };
    let netloc = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_and_port = netloc.rsplit('@').next().unwrap_or("");
    let host = match host_and_port.split_once('[') {
        Some((_, bracketed)) => bracketed.split(']').next().unwrap_or(""),
        None => host_and_port.split(':').next().unwrap_or(""),
    };
    let lowered = host.to_lowercase();
    lowered
        .strip_prefix("www.")
        .map_or(lowered.clone(), str::to_string)
}

pub(super) fn href(url: &str) -> String {
    if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    }
}

pub(super) fn linkable(url: &str) -> bool {
    let lowered = url.trim_start().to_ascii_lowercase();
    ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| lowered.starts_with(scheme))
}

fn mime_comment(mime: &str) -> String {
    let path = format!("{MIME_DIR}/{mime}.xml");
    let comment = fs::read_to_string(path).ok().and_then(|xml| {
        let start = xml.find("<comment>")? + "<comment>".len();
        let end = xml[start..].find("</comment>")? + start;
        Some(unescape_xml(&xml[start..end]))
    });
    comment.unwrap_or_else(|| format!("{mime} type"))
}

fn unescape_xml(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn kind_of(mime: &str, name: &str) -> (DocKind, String) {
    let extension = name
        .rsplit_once('.')
        .map_or(String::new(), |(_, ext)| ext.to_lowercase());
    let ext = extension.as_str();
    let upper_or = |fallback: &str| {
        if ext.is_empty() {
            fallback.to_string()
        } else {
            ext.to_uppercase()
        }
    };
    if mime == "application/pdf" || ext == "pdf" {
        return (DocKind::Pdf, "PDF".into());
    }
    if mime.contains("spreadsheet")
        || mime.contains("excel")
        || matches!(ext, "xls" | "xlsx" | "ods" | "csv")
    {
        return (DocKind::Sheet, upper_or("Sheet"));
    }
    if mime.contains("presentation")
        || mime.contains("powerpoint")
        || matches!(ext, "ppt" | "pptx" | "odp" | "key")
    {
        return (DocKind::Slides, upper_or("Slides"));
    }
    let archive_mime = matches!(
        mime,
        "application/zip" | "application/x-7z-compressed" | "application/x-rar-compressed"
    );
    if archive_mime || matches!(ext, "zip" | "7z" | "rar" | "tar" | "gz") {
        return (DocKind::Archive, ext.to_uppercase());
    }
    if mime.starts_with("text/") || matches!(ext, "txt" | "md" | "doc" | "docx" | "odt" | "rtf") {
        return (DocKind::Text, upper_or("Text"));
    }
    if !ext.is_empty() {
        return (DocKind::File, ext.to_uppercase());
    }
    let what = if mime.is_empty() {
        "File".to_string()
    } else {
        mime_comment(mime)
    };
    (DocKind::File, what)
}

pub(super) fn file_glyph(mime: &str, name: &str) -> &'static str {
    kind_of(mime, name).0.glyph()
}

pub(super) fn moment(ts: i64, tz: &TimeZone) -> String {
    look::fmt(ts, tz, MOMENT)
}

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

pub(super) fn stamp(m: &Map<String, Value>, tz: &TimeZone) -> String {
    let mut at = look::fmt(int(m.get("ts")), tz, "%H:%M");
    if py::truthy_opt(m.get("edited")) {
        at = format!("edited {at}");
    }
    if py::truthy_opt(m.get("starred")) {
        at = format!("\u{2605} {at}");
    }
    if let Some(views) = m.get("views").filter(|v| py::truthy_opt(Some(v))) {
        at = format!("{GLYPH_SEEN} {}  {at}", counted(views));
    }
    at
}

pub(super) fn ticks(status: i64) -> &'static str {
    match status {
        SENDING => "sending",
        DELIVERED => "delivered",
        READ => "read",
        FAILED => "failed",
        _ => "sent",
    }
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

fn yours(m: &Map<String, Value>) -> Vec<String> {
    let answered = strings(m, "yours");
    let yours = if answered.is_empty() {
        vec![text(m, "reacted").to_string()]
    } else {
        answered
    };
    yours
        .iter()
        .map(|emoji| markup::emoji_style(emoji))
        .collect()
}

pub(super) fn reaction_pills(m: &Map<String, Value>) -> Vec<Value> {
    let mine = yours(m);
    let custom = markup::custom_emoji(m);
    let mut counts: Vec<(String, u64)> = Vec::new();
    let mut said: Vec<(String, u64)> = Vec::new();
    for word in py::split(text(m, "reactions")) {
        match (word.parse::<u64>(), said.last_mut()) {
            (Ok(count), Some(last)) if word.bytes().all(|b| b.is_ascii_digit()) => last.1 = count,
            _ => said.push((word.to_string(), 1)),
        }
    }
    for (emoji, count) in said {
        let styled = markup::emoji_style(&emoji);
        match counts.iter_mut().find(|(known, _)| *known == styled) {
            Some(known) => known.1 += count,
            None => counts.push((styled, count)),
        }
    }
    counts
        .into_iter()
        .map(|(emoji, count)| {
            let mut pill = json!({"mine": mine.contains(&emoji), "emoji": emoji, "count": count});
            if let Some(found) = custom.iter().find(|e| e.name == emoji) {
                pill["picture"] = found.picture.clone().into();
            }
            pill
        })
        .collect()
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

fn document_fields(m: &Map<String, Value>, out: &mut Map<String, Value>) {
    let name = Some(text(m, "title"))
        .filter(|t| !t.is_empty())
        .unwrap_or("Document");
    let (kind, what) = kind_of(text(m, "mime"), name);
    let mut said: Vec<String> = Vec::new();
    if !what.is_empty() {
        said.push(what);
    }
    let pages = int(m.get("pages"));
    if pages != 0 {
        said.push(format!("{pages} page{}", if pages == 1 { "" } else { "s" }));
    }
    if py::truthy_opt(m.get("size")) {
        out.insert("doc_size".into(), whole(m, "size").into());
    }
    out.insert("doc_kind".into(), kind.name().into());
    out.insert("doc_line".into(), said.join(" · ").into());
}

fn link_fields(m: &Map<String, Value>, out: &mut Map<String, Value>) {
    let (width, height) = (
        py::number(m.get("width"), 0.0),
        py::number(m.get("height"), 0.0),
    );
    let tall = WIDE_LINK_RATIO * height;
    let wide = py::truthy_opt(m.get("poster")) && width >= tall && tall > 0.0;
    out.insert("wide".into(), wide.into());
    let url = text(m, "url");
    if !url.is_empty() {
        out.insert("site".into(), site(url).into());
        let link = href(url);
        if linkable(&link) {
            out.insert("href".into(), link.into());
        }
    }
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
    out.insert("hue".into(), (crc32(sender.as_bytes()) % HUES).into());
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
