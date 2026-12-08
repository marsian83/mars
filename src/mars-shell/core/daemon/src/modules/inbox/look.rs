use jiff::Timestamp;
use jiff::tz::TimeZone;
use regex::Regex;
use serde_json::{Map, Value, json};
use std::mem;
use std::sync::LazyLock;

use crate::modules::media::unicode;
use crate::util::py;

const SECONDS_PER_DAY: f64 = 86_400.0;

pub(super) static BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)```(.+?)```").expect("the block pattern is valid"));
pub(super) const LINK_ENDS_BEFORE: &str =
    ".,;:!?)]}\"'>\u{201d}\u{2019}\u{bb}\u{203a}\u{300d}\u{300f}\u{2026}";
pub(super) static LINK: LazyLock<Regex> = LazyLock::new(|| {
    let ends_before = regex::escape(LINK_ENDS_BEFORE);
    Regex::new(&format!(
        r#"https?://[^\s\x1c-\x1f<>"']+[^\s\x1c-\x1f<>"'{ends_before}]"#
    ))
    .expect("the link pattern is valid")
});

pub(super) fn word(c: char) -> bool {
    c == '_' || unicode::alnum(c)
}

fn is_edge(neighbour: Option<&char>, mark: char) -> bool {
    neighbour.is_none_or(|&c| !(word(c) || c == mark))
}

fn closing_mark(chars: &[char], open: usize, mark: char) -> Option<usize> {
    let before = open.checked_sub(1).and_then(|i| chars.get(i));
    let first_inside = *chars.get(open + 1)?;
    if chars[open] != mark || !is_edge(before, mark) || py::space(first_inside) {
        return None;
    }
    let close = (open + 1..chars.len()).find(|&i| chars[i] == mark || chars[i] == '\n')?;
    let closes = chars[close] == mark
        && close >= open + 2
        && !py::space(chars[close - 1])
        && is_edge(chars.get(close + 1), mark);
    closes.then_some(close)
}

pub(super) enum Piece {
    Plain(String),
    Marked(String),
}

pub(super) fn split_marks(text: &str, mark: char) -> Vec<Piece> {
    let chars: Vec<char> = text.chars().collect();
    let mut pieces = Vec::new();
    let mut plain = String::new();
    let mut at = 0;
    while at < chars.len() {
        if let Some(close) = closing_mark(&chars, at, mark) {
            pieces.push(Piece::Plain(mem::take(&mut plain)));
            pieces.push(Piece::Marked(chars[at + 1..close].iter().collect()));
            at = close + 1;
        } else {
            plain.push(chars[at]);
            at += 1;
        }
    }
    pieces.push(Piece::Plain(plain));
    pieces
}

fn unmark(text: &str, mark: char) -> String {
    split_marks(text, mark)
        .into_iter()
        .map(|piece| match piece {
            Piece::Plain(words) | Piece::Marked(words) => words,
        })
        .collect()
}

pub(super) fn plain(text: &str) -> String {
    let unblocked = BLOCK.replace_all(text, "$1");
    let mut joined = String::with_capacity(unblocked.len());
    let mut at = 0;
    let piece = |part: &str, out: &mut String| {
        let mut p = unmark(part, '`');
        for m in ['*', '_', '~'] {
            p = unmark(&p, m);
        }
        out.push_str(&p);
    };
    for link in LINK.find_iter(&unblocked) {
        piece(&unblocked[at..link.start()], &mut joined);
        joined.push_str(link.as_str());
        at = link.end();
    }
    piece(&unblocked[at..], &mut joined);
    py::split(&joined).join(" ")
}

pub(super) fn local(t: i64, tz: &TimeZone) -> Option<jiff::Zoned> {
    Timestamp::from_second(t)
        .ok()
        .map(|ts| ts.to_zoned(tz.clone()))
}

pub(super) fn day_start(t: i64, tz: &TimeZone) -> i64 {
    let Some(z) = local(t, tz) else { return t };
    tz.to_ambiguous_zoned(z.date().to_datetime(jiff::civil::Time::midnight()))
        .compatible()
        .map_or(t, |m| m.timestamp().as_second())
}

pub(super) fn days_ago(t: i64, now: i64, tz: &TimeZone) -> i64 {
    py::round((day_start(now, tz) - day_start(t, tz)) as f64 / SECONDS_PER_DAY)
}

pub(super) fn fmt(t: i64, tz: &TimeZone, f: &str) -> String {
    local(t, tz)
        .map(|z| z.strftime(f).to_string())
        .unwrap_or_default()
}

pub(super) fn when(t: i64, now: i64, tz: &TimeZone) -> String {
    if t == 0 {
        return String::new();
    }
    match days_ago(t, now, tz) {
        d if d <= 0 => fmt(t, tz, "%H:%M"),
        1 => "Yesterday".into(),
        d if d < 7 => fmt(t, tz, "%a"),
        _ => fmt(t, tz, "%-d %b"),
    }
}

pub(super) fn day_name(t: i64, now: i64, tz: &TimeZone) -> String {
    match days_ago(t, now, tz) {
        d if d <= 0 => "Today".into(),
        1 => "Yesterday".into(),
        d if d < 7 => fmt(t, tz, "%A"),
        d if d > 300 => fmt(t, tz, "%-d %B %Y"),
        _ => fmt(t, tz, "%A %-d %B"),
    }
}

pub(super) fn last_seen(t: i64, now: i64, tz: &TimeZone) -> String {
    match days_ago(t, now, tz) {
        d if d <= 0 => format!("last seen {}", fmt(t, tz, "%H:%M")),
        1 => format!("last seen yesterday {}", fmt(t, tz, "%H:%M")),
        _ => format!("last seen {}", fmt(t, tz, "%-d %b")),
    }
}

pub(super) use crate::util::py::int_of as int;

pub(super) fn text<'a>(m: &'a Map<String, Value>, key: &str) -> &'a str {
    m.get(key).and_then(Value::as_str).unwrap_or("")
}

pub(super) fn faces(people: Option<&Value>) -> Vec<Value> {
    let face = |pair: &Value| {
        let field = |i: usize| pair.get(i).and_then(Value::as_str).unwrap_or_default();
        json!({"name": field(0), "picture": field(1)})
    };
    people
        .and_then(Value::as_array)
        .map(|people| people.iter().map(face).collect())
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Writes {
    Chats,
    Mail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Create {
    pub label: &'static str,
    pub action: &'static str,
}

const NEW_MAIL: Create = Create {
    label: "New mail",
    action: "new_mail",
};
const NEW_CHANNEL: Create = Create {
    label: "New channel",
    action: "new_channel",
};
const BROWSE_CHANNELS: Create = Create {
    label: "Browse channels",
    action: "browse",
};

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is one thing an app can do, independent of the others"
)]
pub(super) struct App {
    pub name: &'static str,
    pub glyph: &'static str,
    pub tint: &'static str,
    pub status: bool,
    pub status_text: bool,
    pub calls: bool,
    pub groups_for_you: bool,
    pub writes: Writes,
    pub replies: bool,
    pub availability: bool,
    pub pauses: bool,
    pub schedules: bool,
    pub finds: bool,
    pub creates: &'static [Create],
}

const APPS: [App; 4] = [
    App {
        name: "WhatsApp",
        glyph: "\u{F05A3}",
        tint: "green",
        status: true,
        status_text: true,
        calls: true,
        groups_for_you: true,
        writes: Writes::Chats,
        replies: false,
        availability: false,
        pauses: false,
        schedules: false,
        finds: false,
        creates: &[],
    },
    App {
        name: "Telegram",
        glyph: "\u{F2C6}",
        tint: "teal",
        status: true,
        status_text: false,
        calls: false,
        groups_for_you: false,
        writes: Writes::Chats,
        replies: false,
        availability: false,
        pauses: false,
        schedules: false,
        finds: false,
        creates: &[],
    },
    App {
        name: "Gmail",
        glyph: "\u{F02AB}",
        tint: "orange",
        status: false,
        status_text: false,
        calls: false,
        groups_for_you: false,
        writes: Writes::Mail,
        replies: false,
        availability: false,
        pauses: false,
        schedules: false,
        finds: true,
        creates: &[NEW_MAIL],
    },
    App {
        name: "Slack",
        glyph: "\u{F04B1}",
        tint: "purple",
        status: false,
        status_text: false,
        calls: false,
        groups_for_you: false,
        writes: Writes::Chats,
        replies: true,
        availability: true,
        pauses: true,
        schedules: true,
        finds: true,
        creates: &[NEW_CHANNEL, BROWSE_CHANNELS],
    },
];
const UNKNOWN: App = App {
    name: "",
    glyph: "\u{F0361}",
    tint: "fg",
    status: false,
    status_text: false,
    calls: false,
    groups_for_you: false,
    writes: Writes::Chats,
    replies: false,
    availability: false,
    pauses: false,
    schedules: false,
    finds: false,
    creates: &[],
};
pub(super) const GLYPH_FOR_YOU: &str = "\u{F02D1}";
pub(super) const GLYPH_ALL: &str = "\u{F0361}";

impl App {
    pub(super) fn is_mail(&self) -> bool {
        self.writes == Writes::Mail
    }
}

pub(super) fn app_of(service: &str) -> &'static App {
    let app = service.trim_end_matches(|c: char| c.is_ascii_digit());
    APPS.iter()
        .find(|a| a.name.eq_ignore_ascii_case(app))
        .unwrap_or(&UNKNOWN)
}

pub(super) fn app_name(service: &str) -> String {
    let app = app_of(service);
    if app.name.is_empty() {
        service.to_string()
    } else {
        app.name.to_string()
    }
}

const CHANNEL_KINDS: [&str; 2] = ["channel", "private"];
const LISTED_ELSEWHERE_KINDS: [&str; 3] = ["threads", "activity", "scheduled"];

pub(super) fn is_channel(chat: &Map<String, Value>) -> bool {
    CHANNEL_KINDS.contains(&text(chat, "kind"))
}

fn is_listed_elsewhere(chat: &Map<String, Value>) -> bool {
    LISTED_ELSEWHERE_KINDS.contains(&text(chat, "kind"))
}

pub(super) fn has_new_replies(chat: &Map<String, Value>) -> bool {
    int(chat.get("replies_unread")) > 0
}

pub(super) fn shown_beyond_its_account(chat: &Map<String, Value>) -> bool {
    if is_listed_elsewhere(chat) {
        return false;
    }
    if !app_of(text(chat, "service")).replies || has_new_replies(chat) || !is_channel(chat) {
        return true;
    }
    let unread = int(chat.get("unread")) > 0;
    for_you(chat)
        || py::truthy_opt(chat.get("marked"))
        || (py::truthy_opt(chat.get("loud")) && unread)
}

pub(super) fn for_you(chat: &Map<String, Value>) -> bool {
    let t = |k: &str| py::truthy_opt(chat.get(k));
    if t("archived") {
        return false;
    }
    if has_new_replies(chat) {
        return true;
    }
    if !(t("unread") || t("marked")) {
        return false;
    }
    if t("mentioned") {
        return true;
    }
    if t("muted") || t("stranger") {
        return false;
    }
    !t("group") || app_of(text(chat, "service")).groups_for_you
}

#[cfg(test)]
mod goldens {
    use std::collections::HashMap;

    use super::*;

    const GOLDENS: &str = include_str!("../../../../goldens/inbox_look.jsonl");

    #[test]
    fn text_times_and_for_you_against_their_python() {
        let (mut texts, mut times, mut chats) = (0, 0, 0);
        let mut zones: HashMap<String, TimeZone> = HashMap::new();
        for line in GOLDENS.lines() {
            let c: Value = serde_json::from_str(line).unwrap();
            if let Some(t) = c.get("plain").and_then(Value::as_str) {
                assert_eq!(plain(t), c["out"].as_str().unwrap(), "{line}");
                texts += 1;
            } else if let Some(zone) = c.get("zone").and_then(Value::as_str) {
                let tz = zones
                    .entry(zone.to_string())
                    .or_insert_with(|| TimeZone::get(zone).unwrap());
                let (now, t) = (c["now"].as_i64().unwrap(), c["t"].as_i64().unwrap());
                assert_eq!(when(t, now, tz), c["when"].as_str().unwrap(), "{line}");
                if t != 0 {
                    assert_eq!(
                        day_name(t, now, tz),
                        c["day_name"].as_str().unwrap(),
                        "{line}"
                    );
                    assert_eq!(
                        last_seen(t, now, tz),
                        c["last_seen"].as_str().unwrap(),
                        "{line}"
                    );
                }
                times += 1;
            } else if let Some(chat) = c.get("chat") {
                assert_eq!(
                    for_you(chat.as_object().unwrap()),
                    c["for_you"].as_bool().unwrap(),
                    "{line}"
                );
                chats += 1;
            }
        }
        assert_eq!((texts, times, chats), (2377, 5160, 598));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telegram_has_stories_but_no_text_posts() {
        let (whatsapp, telegram) = (app_of("WhatsApp"), app_of("Telegram2"));
        assert!(whatsapp.status && whatsapp.status_text);
        assert!(telegram.status && !telegram.status_text);
        assert!(!app_of("Slack").status && !app_of("Gmail").status_text);
    }
}
