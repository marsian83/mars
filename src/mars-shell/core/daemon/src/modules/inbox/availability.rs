use jiff::tz::TimeZone;
use serde_json::{Map, Value};

use super::look::{self, int, text};
use super::markup;
use crate::util::date_words;
use crate::util::py;

pub(super) type Availability = Map<String, Value>;

const KEYS: [&str; 8] = [
    "presence",
    "paused",
    "paused_until",
    "huddling",
    "status_emoji",
    "status_emoji_file",
    "status_text",
    "status_until",
];
const DAYS_SAID_BY_NAME: i64 = 7;

pub(super) fn person(chat: &Map<String, Value>) -> &str {
    text(chat, "person")
}

pub(super) fn overlaid(chat: &Map<String, Value>, known: Option<&Availability>) -> Availability {
    KEYS.iter()
        .filter_map(|key| {
            let value = known
                .and_then(|known| known.get(*key))
                .or_else(|| chat.get(*key))?;
            Some(((*key).to_string(), value.clone()))
        })
        .collect()
}

pub(super) fn learned(known: &mut Availability, came: &Map<String, Value>) {
    for key in KEYS {
        if let Some(value) = came.get(key) {
            known.insert(key.into(), value.clone());
        }
    }
}

fn lasts(until: i64, now: i64) -> bool {
    until == 0 || until > now
}

pub(super) fn paused_now(a: &Availability, now: i64) -> bool {
    py::truthy_opt(a.get("paused")) && lasts(int(a.get("paused_until")), now)
}

fn status_now(a: &Availability, now: i64) -> bool {
    lasts(int(a.get("status_until")), now)
}

pub(super) fn mark(a: &Availability, now: i64) -> &'static str {
    if py::truthy_opt(a.get("huddling")) {
        return "huddle";
    }
    match (text(a, "presence"), paused_now(a, now)) {
        ("active", true) => "active-paused",
        ("away", true) => "away-paused",
        ("active", false) => "active",
        ("away", false) => "away",
        _ => "",
    }
}

pub(super) fn is_custom(emoji: &str) -> bool {
    emoji.len() > 2 && emoji.starts_with(':') && emoji.ends_with(':')
}

pub(super) fn shown_emoji(emoji: &str, file: &str) -> (String, String) {
    if !file.is_empty() {
        (String::new(), file.to_string())
    } else if is_custom(emoji) {
        (String::new(), String::new())
    } else {
        (emoji.to_string(), String::new())
    }
}

pub(super) fn until_words(t: i64, now: i64, tz: &TimeZone) -> String {
    let time = look::fmt(t, tz, date_words::time());
    match -look::days_ago(t, now, tz) {
        ahead if ahead <= 0 => time,
        1 => format!("tomorrow {time}"),
        ahead if ahead < DAYS_SAID_BY_NAME => format!("{} {time}", look::fmt(t, tz, "%A")),
        _ => look::fmt(t, tz, date_words::day()),
    }
}

fn with_until(words: &str, until: i64, now: i64, tz: &TimeZone) -> String {
    if until > now {
        format!("{words} until {}", until_words(until, now, tz))
    } else {
        words.to_string()
    }
}

pub(super) fn status_line(a: &Availability, now: i64, tz: &TimeZone) -> String {
    let mut parts = Vec::new();
    if py::truthy_opt(a.get("huddling")) {
        parts.push("In a huddle".to_string());
    }
    let words = text(a, "status_text");
    if !words.is_empty() && status_now(a, now) {
        parts.push(with_until(words, int(a.get("status_until")), now, tz));
    }
    if paused_now(a, now) {
        let until = int(a.get("paused_until"));
        parts.push(with_until("Notifications paused", until, now, tz));
    }
    parts.join(" · ")
}

pub(super) fn dress(row: &mut Map<String, Value>, a: &Availability, now: i64) {
    row.extend(a.clone());
    let (emoji, file) = if status_now(a, now) {
        shown_emoji(text(a, "status_emoji"), text(a, "status_emoji_file"))
    } else {
        (String::new(), String::new())
    };
    row.insert("mark".into(), mark(a, now).into());
    row.insert("status_emoji".into(), emoji.into());
    row.insert("status_emoji_file".into(), file.into());
}

pub(super) fn dress_sender(row: &mut Map<String, Value>, m: &Map<String, Value>) {
    let emoji = text(m, "sender_emoji");
    if emoji.is_empty() {
        return;
    }
    let file = markup::custom_emoji(m)
        .into_iter()
        .find(|custom| custom.name == emoji)
        .map(|custom| custom.picture)
        .unwrap_or_default();
    let (shown, file) = shown_emoji(emoji, &file);
    row.insert("sender_emoji".into(), shown.into());
    row.insert("sender_emoji_file".into(), file.into());
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const NOW: i64 = 1_763_470_800;

    fn of(v: Value) -> Availability {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn a_huddle_wins_then_a_pause() {
        let paused = of(json!({"presence": "away", "paused": true, "paused_until": NOW + 60}));
        assert_eq!(mark(&paused, NOW), "away-paused");
        assert_eq!(mark(&paused, NOW + 61), "away");
        let huddling = of(json!({"presence": "active", "paused": true, "huddling": true}));
        assert_eq!(mark(&huddling, NOW), "huddle");
        assert_eq!(mark(&of(json!({"presence": "active"})), NOW), "active");
        assert_eq!(mark(&of(json!({})), NOW), "");
    }

    #[test]
    fn the_line_says_the_status_the_pause_and_the_huddle() {
        let tz = TimeZone::get("Asia/Kolkata").unwrap();
        let a = of(
            json!({"status_text": "Out sick", "status_until": NOW + 3600, "paused": true,
                          "paused_until": NOW + 86_400, "huddling": true}),
        );
        let line = status_line(&a, NOW, &tz);
        let soon = look::fmt(NOW + 3600, &tz, "%H:%M");
        let tomorrow = look::fmt(NOW + 86_400, &tz, "%H:%M");
        assert_eq!(
            line,
            format!(
                "In a huddle · Out sick until {soon} · Notifications paused until tomorrow {tomorrow}"
            )
        );
        let expired = of(json!({"status_text": "Lunch", "status_until": NOW - 1}));
        assert_eq!(status_line(&expired, NOW, &tz), "");
    }

    #[test]
    fn a_custom_emoji_shows_as_its_picture_or_not_at_all() {
        assert_eq!(shown_emoji("🌴", ""), ("🌴".into(), String::new()));
        assert_eq!(
            shown_emoji(":shipit:", "/c/shipit.png"),
            (String::new(), "/c/shipit.png".into())
        );
        assert_eq!(shown_emoji(":shipit:", ""), (String::new(), String::new()));
        let mut row = Map::new();
        let m = of(json!({"sender_emoji": ":shipit:", "emoji": [[":shipit:", "/c/s.png"]]}));
        dress_sender(&mut row, &m);
        assert_eq!(
            Value::Object(row),
            json!({"sender_emoji": "", "sender_emoji_file": "/c/s.png"})
        );
    }
}
