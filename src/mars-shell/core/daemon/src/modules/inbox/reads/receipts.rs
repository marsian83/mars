use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::super::look::{self, int};

use crate::util::date_words;

const NO_TIME: &str = "\u{2014}";

pub(super) fn receipt_when(t: i64, now: i64, tz: &TimeZone) -> String {
    let clock = look::fmt(t, tz, date_words::time());
    match look::days_ago(t, now, tz) {
        d if d <= 0 => format!("Today {clock}"),
        1 => format!("Yesterday {clock}"),
        d if d < 7 => format!("{} {clock}", look::fmt(t, tz, "%a")),
        _ => format!("{} {clock}", look::fmt(t, tz, date_words::day())),
    }
}

struct Receipt {
    name: String,
    delivered: i64,
    read: i64,
    played: i64,
}

fn receipts(answer: &Value) -> Vec<Receipt> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| Receipt {
            name: row[1].as_str().unwrap_or_default().to_string(),
            delivered: int(row.get(2)),
            read: int(row.get(3)),
            played: int(row.get(4)),
        })
        .collect()
}

fn receipt_row(name: &str, at: i64, now: i64, tz: &TimeZone) -> Value {
    let when = if at == 0 {
        NO_TIME.to_string()
    } else {
        receipt_when(at, now, tz)
    };
    json!({"name": name, "when": when})
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Heard {
    Voice,
    Other,
}

pub(super) fn info_sections(
    answer: &Value,
    group: bool,
    heard: Heard,
    now: i64,
    tz: &TimeZone,
) -> Value {
    let rows = receipts(answer);
    let voice = heard == Heard::Voice;
    let Some(first) = rows.first() else {
        return json!({"sections": []});
    };
    if !group {
        let mut lines = Vec::new();
        if voice {
            lines.push(receipt_row("Played", first.played, now, tz));
        }
        lines.push(receipt_row("Read", first.read, now, tz));
        lines.push(receipt_row("Delivered", first.delivered, now, tz));
        return json!({"sections": [{"title": "", "rows": lines}]});
    }
    let mut sections: Vec<(&str, Vec<(&str, i64)>)> = Vec::new();
    if voice {
        let played = rows
            .iter()
            .filter(|r| r.played != 0)
            .map(|r| (r.name.as_str(), r.played));
        sections.push(("Played by", played.collect()));
    }
    let read = rows
        .iter()
        .filter(|r| r.read != 0 && !(voice && r.played != 0))
        .map(|r| (r.name.as_str(), r.read));
    sections.push(("Read by", read.collect()));
    let delivered = rows
        .iter()
        .filter(|r| r.delivered != 0 && r.read == 0)
        .map(|r| (r.name.as_str(), r.delivered));
    sections.push(("Delivered to", delivered.collect()));
    let shown: Vec<Value> = sections
        .into_iter()
        .filter(|(_, people)| !people.is_empty())
        .map(|(title, mut people)| {
            people.sort_by_key(|&(_, at)| std::cmp::Reverse(at));
            let lines: Vec<Value> = people
                .iter()
                .map(|&(name, at)| receipt_row(name, at, now, tz))
                .collect();
            json!({"title": title, "rows": lines})
        })
        .collect();
    json!({"sections": shown})
}
