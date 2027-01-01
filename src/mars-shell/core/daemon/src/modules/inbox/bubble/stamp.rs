use jiff::tz::TimeZone;
use serde_json::{Map, Value};

use super::super::look::{self, int};
use crate::util::date_words;
use crate::util::py;

pub(crate) const SENDING: i64 = 0;
const DELIVERED: i64 = 2;
const READ: i64 = 3;
pub(crate) const FAILED: i64 = 9;
const GLYPH_SEEN: &str = "\u{F06D0}";

pub(super) fn counted(views: &Value) -> String {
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

pub(crate) fn moment(ts: i64, tz: &TimeZone) -> String {
    let day = look::fmt(ts, tz, date_words::day_and_year());
    format!("{day}, {}", look::fmt(ts, tz, date_words::time()))
}

pub(super) fn stamp(m: &Map<String, Value>, tz: &TimeZone) -> String {
    let mut at = look::fmt(int(m.get("ts")), tz, date_words::time());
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
