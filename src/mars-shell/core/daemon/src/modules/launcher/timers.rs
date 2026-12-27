use std::cmp::Ordering;
use std::fs;
use std::path::Path;

use jiff::tz::TimeZone;
use serde_json::Value;
use serde_json::json;

use super::act::Act;
use super::calc::Phrasing;
use super::row::NOTE_KEY;
use super::row::Row;
use super::text::lower;
use super::text::split;
use super::things::Thing;
use super::when;

const GLYPH_TIMER: &str = "\u{F051B}";
const GLYPH_REMINDER: &str = "\u{F009E}";
const ASKED_SCORE: f64 = 120.0;
const SCORE: f64 = 95.0;
pub(super) const RINGING: &str = "ringing";
const WORDS: &str = "timer timers reminder reminders alarm alarms countdown";

pub(super) fn kind_name(kind: &str) -> &'static str {
    match kind {
        "timer" => "Timer",
        "alarm" => "Alarm",
        _ => "Reminder",
    }
}

#[must_use]
pub fn glyph(kind: &str) -> &'static str {
    if kind == "timer" {
        GLYPH_TIMER
    } else {
        GLYPH_REMINDER
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub id: String,
    pub due: f64,
    pub kind: String,
    pub label: String,
    pub length: f64,
    pub set: f64,
}

fn entries(path: &Path) -> Vec<Value> {
    let read = fs::read(path)
        .ok()
        .and_then(|text| serde_json::from_slice::<Value>(&text).ok());
    match read {
        Some(Value::Array(entries)) => entries,
        _ => Vec::new(),
    }
}

#[must_use]
pub(super) fn rings(entry: &Value) -> bool {
    entry[RINGING] == true
}

#[must_use]
pub fn load(path: &Path) -> Vec<Pending> {
    entries(path)
        .iter()
        .filter(|entry| !rings(entry))
        .filter_map(pending_of)
        .collect()
}

#[must_use]
pub(super) fn still_ringing(path: &Path) -> Vec<Pending> {
    entries(path)
        .iter()
        .filter(|entry| rings(entry))
        .filter_map(pending_of)
        .collect()
}

#[must_use]
pub(super) fn pending_of(entry: &Value) -> Option<Pending> {
    Some(Pending {
        id: entry.get("id")?.as_str()?.to_string(),
        due: entry.get("due")?.as_f64()?,
        kind: entry.get("kind")?.as_str()?.to_string(),
        label: entry
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        length: entry.get("length").and_then(Value::as_f64).unwrap_or(0.0),
        set: entry.get("set").and_then(Value::as_f64).unwrap_or(0.0),
    })
}

#[must_use]
pub fn title(pending: &Pending) -> String {
    if !pending.label.is_empty() {
        return pending.label.clone();
    }
    if pending.kind == "timer" {
        format!("{} timer", when::length_text(pending.length))
    } else {
        kind_name(&pending.kind).into()
    }
}

#[must_use]
pub(super) fn rows(
    text: &str,
    phrasing: Phrasing,
    pending: &[Pending],
    now: f64,
    tz: &TimeZone,
) -> Vec<Row> {
    let Some(asked) = when::read(text, now, tz) else {
        return none_set(text, pending);
    };
    if phrasing == Phrasing::Conversion && !asked.asked && split(&asked.label).len() < 2 {
        return vec![];
    }
    let (title, sub) = if asked.kind == "timer" {
        timer_title_and_sub(&asked, now, tz)
    } else {
        reminder_title_and_sub(&asked, now, tz)
    };
    let score = if asked.asked { ASKED_SCORE } else { SCORE };
    let mut row = Row::new(title, kind_name(asked.kind), score, "timer:new".to_string());
    row.sub = sub;
    row.glyph = glyph(asked.kind).into();
    row.act = Some(Act::command(
        "launcher.set_timer",
        json!({"kind": asked.kind, "label": asked.label, "length": asked.length, "due": asked.due}),
    ));
    vec![row]
}

fn timer_title_and_sub(asked: &when::When, now: f64, tz: &TimeZone) -> (String, String) {
    let rings = when::rings_text(asked.due, now, tz);
    let length = when::length_text(asked.length);
    if asked.label.is_empty() {
        (format!("{length} timer"), format!("Rings {rings}"))
    } else {
        (asked.label.clone(), format!("{length} · rings {rings}"))
    }
}

fn reminder_title_and_sub(asked: &when::When, now: f64, tz: &TimeZone) -> (String, String) {
    let title = if asked.label.is_empty() {
        kind_name(asked.kind).to_string()
    } else {
        asked.label.clone()
    };
    let sub = format!(
        "{} · in {}",
        when::day_text(asked.due, now, tz),
        when::length_text(asked.due - now)
    );
    (title, sub)
}

fn none_set(text: &str, pending: &[Pending]) -> Vec<Row> {
    let lowered = lower(text);
    let words = split(&lowered);
    let known: Vec<&str> = WORDS.split(' ').collect();
    if words.is_empty() || !words.iter().all(|w| known.contains(w)) || !pending.is_empty() {
        return vec![];
    }
    let mut row = Row::new(
        "No Timers or Reminders Set".to_string(),
        "Timer",
        SCORE,
        NOTE_KEY.to_string(),
    );
    row.glyph = GLYPH_TIMER.into();
    row.sub = "Type one to set it: tea 10m, timer 25, dentist tomorrow 9am".into();
    vec![row]
}

#[must_use]
pub(super) fn things(pending: &[Pending], now: f64, tz: &TimeZone) -> Vec<Thing> {
    let mut soonest_first: Vec<&Pending> = pending.iter().collect();
    soonest_first.sort_by(|a, b| a.due.partial_cmp(&b.due).unwrap_or(Ordering::Equal));
    soonest_first
        .into_iter()
        .map(|pending| pending_thing(pending, now, tz))
        .collect()
}

fn pending_thing(pending: &Pending, now: f64, tz: &TimeZone) -> Thing {
    let title = title(pending);
    let sub = format!(
        "{} left · rings {}",
        when::left_text((pending.due - now).max(0.0)),
        when::rings_text(pending.due, now, tz)
    );
    Thing::new(title.clone(), kind_name(&pending.kind), WORDS)
        .sub(sub)
        .glyph(glyph(&pending.kind))
        .verbs(&["off"])
        .confirm(format!("Cancel {title}? Enter again to cancel it"))
        .key(format!("timer:{}", pending.id))
        .act(Act::command(
            "launcher.cancel_timer",
            json!({"id": pending.id}),
        ))
}
