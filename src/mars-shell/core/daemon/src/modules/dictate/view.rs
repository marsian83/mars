use jiff::Timestamp;
use jiff::Zoned;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::history::Dictation;
use crate::util::date_words;
use crate::util::desktop::AppIndex;

const ROWS_SHOWN: usize = 400;

fn zoned_at(seconds: f64) -> Option<Zoned> {
    let milliseconds = (seconds * 1e3).round().clamp(-1e15, 1e15);
    Timestamp::from_millisecond(milliseconds_of(milliseconds))
        .ok()
        .map(|moment| moment.to_zoned(TimeZone::system()))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "rounded and clamped to a range an i64 holds"
)]
fn milliseconds_of(rounded: f64) -> i64 {
    rounded as i64
}

fn day_name(then: &Zoned, today: Date) -> String {
    match (today - then.date()).get_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => then
            .strftime(date_words::long_weekday_and_day())
            .to_string(),
    }
}

fn row(entry: &Dictation, id: &str, apps: &AppIndex, today: Date) -> Value {
    let then = zoned_at(entry.t);
    let clock = then
        .as_ref()
        .map(|moment| moment.strftime(date_words::time()).to_string())
        .unwrap_or_default();
    let day = then
        .as_ref()
        .map(|moment| day_name(moment, today))
        .unwrap_or_default();
    let (sub, icons) = if entry.app.is_empty() {
        (clock, Vec::new())
    } else {
        match apps.app_for(&entry.app) {
            Some(app) => (
                format!("{clock} · {}", app.name),
                app.icon.into_iter().collect(),
            ),
            None => (format!("{clock} · {}", entry.app), Vec::new()),
        }
    };
    json!({"id": id, "t": entry.t, "text": entry.text, "app": entry.app, "icons": icons,
           "day": day, "sub": sub})
}

pub(super) fn rows(newest_first: &[Dictation], apps: &AppIndex, now: &Zoned) -> Vec<Value> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for entry in newest_first.iter().take(ROWS_SHOWN) {
        let base = format!("{:.3}", entry.t);
        let same_before = seen.iter().filter(|id| **id == base).count();
        seen.push(base.clone());
        let id = if same_before == 0 {
            base
        } else {
            format!("{base}-{}", same_before + 1)
        };
        out.push(row(entry, &id, apps, now.date()));
    }
    out
}
