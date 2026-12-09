use jiff::Zoned;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::Value;
use serde_json::json;

use super::clock::milliseconds;
use super::events::Event;
use super::view;
use crate::modules::launcher::timers;
use crate::modules::launcher::timers::Pending;

const MOST_DAYS_IN_A_RANGE: i32 = 62;
const ALL_DAY_SORTS_AT: f64 = 0.0;

pub(super) fn event_row(event: &Event, day: Date, now: &Zoned) -> Value {
    json!({
        "id": format!("{day}|{}", event.key()), "day": day.to_string(), "kind": "event",
        "key": event.key(), "title": event.title,
        "start": milliseconds(&event.start), "end": milliseconds(&event.end),
        "all_day": event.all_day, "color": event.color,
        "link": if event.link.is_empty() { Value::Null } else { Value::from(event.link.clone()) },
        "sub": view::sub(event, day, now), "past": view::past(event, now),
        "join": view::join(event, now).as_str(),
    })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "rounded to whole milliseconds first, and any clock time in milliseconds fits an i64"
)]
pub(super) fn timer_row(timer: &Pending, day: Date, now: &Zoned, here: &TimeZone) -> Value {
    let now_seconds = now.timestamp().as_microsecond() as f64 / 1e6;
    let kind = if timer.kind == "timer" {
        "timer"
    } else {
        "reminder"
    };
    json!({"id": format!("{day}|{}", timer.id), "day": day.to_string(), "kind": kind,
           "key": timer.id, "title": timers::title(timer), "glyph": timers::glyph(&timer.kind),
           "due": (timer.due * 1000.0).round() as i64,
           "sub": view::timer_sub(timer.due, now_seconds, here)})
}

pub(super) fn agenda(
    day: Date,
    events: &[Event],
    pending: &[Pending],
    now: &Zoned,
    here: &TimeZone,
) -> Vec<Value> {
    let mut rows: Vec<(f64, Value)> = events
        .iter()
        .map(|event| {
            let sorts_at = if event.all_day {
                ALL_DAY_SORTS_AT
            } else {
                event.start.timestamp().as_second() as f64
            };
            (sorts_at, event_row(event, day, now))
        })
        .collect();
    for timer in pending {
        let due_day =
            view::instant_of_seconds(timer.due).map(|due| due.to_zoned(here.clone()).date());
        if due_day == Some(day) {
            rows.push((timer.due, timer_row(timer, day, now, here)));
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, row)| row).collect()
}

pub(super) fn days_of_topic(topic: &str) -> Option<(Date, Date)> {
    let (_, args) = mars_core_proto::topic::split(topic)?;
    let from: Date = args.first()?.parse().ok()?;
    let to: Date = args.get(1)?.parse().ok()?;
    let last_allowed = from
        .checked_add(jiff::Span::new().days(MOST_DAYS_IN_A_RANGE - 1))
        .ok()?;
    let to = to.min(last_allowed);
    (from <= to).then_some((from, to))
}

pub(super) fn days_from(from: Date, to: Date) -> impl Iterator<Item = Date> {
    std::iter::successors(Some(from), |day| day.tomorrow().ok()).take_while(move |day| *day <= to)
}
