use jiff::Timestamp;
use jiff::Zoned;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use super::events::Event;
use crate::modules::launcher::when::left_text;
use crate::util::age;
use crate::util::date_words;

const JOIN_IS_PRIMARY_WITHIN_SECONDS: f64 = 10.0 * 60.0;
const SECONDS_PER_HOUR: i64 = 3600;
const ALMOST_A_SECOND: f64 = 0.999;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum JoinStyle {
    Hidden,
    Primary,
    Pill,
}

impl JoinStyle {
    #[must_use]
    pub(super) fn as_str(self) -> &'static str {
        match self {
            JoinStyle::Hidden => "hidden",
            JoinStyle::Primary => "primary",
            JoinStyle::Pill => "pill",
        }
    }
}

pub(super) struct Hero {
    pub day: String,
    pub weekday: String,
    pub month_and_week: String,
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "rounded to whole microseconds first, and any clock time in microseconds fits an i64"
)]
#[must_use]
pub(super) fn instant_of_seconds(seconds: f64) -> Option<Timestamp> {
    Timestamp::from_microsecond((seconds * 1e6).round() as i64).ok()
}

fn seconds_between(later: &Zoned, earlier: &Zoned) -> f64 {
    later
        .timestamp()
        .as_nanosecond()
        .saturating_sub(earlier.timestamp().as_nanosecond()) as f64
        / 1e9
}

fn hours_and_minutes(moment: &Zoned) -> String {
    moment.strftime(date_words::time()).to_string()
}

fn time_span(event: &Event) -> String {
    format!(
        "{} – {}",
        hours_and_minutes(&event.start),
        hours_and_minutes(&event.end)
    )
}

fn time_left(event: &Event, now: &Zoned) -> String {
    format!("Now · {} left", left_text(seconds_between(&event.end, now)))
}

#[must_use]
pub(super) fn sub(event: &Event, selected: Date, now: &Zoned) -> String {
    if event.all_day {
        let days = (event.end.date() - event.start.date()).get_days();
        if days <= 1 {
            return "All day".into();
        }
        let day_number = (selected - event.start.date()).get_days() + 1;
        return format!("All day · day {day_number} of {days}");
    }
    if event.start.timestamp() <= now.timestamp() && now.timestamp() < event.end.timestamp() {
        return time_left(event, now);
    }
    time_span(event)
}

#[must_use]
pub(super) fn past(event: &Event, now: &Zoned) -> bool {
    event.end.timestamp() <= now.timestamp()
}

#[must_use]
pub(super) fn join(event: &Event, now: &Zoned) -> JoinStyle {
    if event.link.is_empty() || past(event, now) {
        JoinStyle::Hidden
    } else if seconds_between(&event.start, now) <= JOIN_IS_PRIMARY_WITHIN_SECONDS {
        JoinStyle::Primary
    } else {
        JoinStyle::Pill
    }
}

#[must_use]
pub(super) fn next<'events>(
    today: &'events [Event],
    tomorrow: &'events [Event],
    day: Date,
    now: &Zoned,
) -> Option<(&'events Event, String)> {
    let event = today
        .iter()
        .chain(tomorrow)
        .find(|event| !event.all_day && event.end.timestamp() > now.timestamp())?;
    let starts_in = seconds_between(&event.start, now);
    let text = if starts_in <= 0.0 {
        time_left(event, now)
    } else if event.start.date() == day {
        format!("In {} · {}", left_text(starts_in), time_span(event))
    } else {
        format!("Tomorrow · {}", time_span(event))
    };
    Some((event, text))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "truncated toward zero as Python's int() does; a countdown is far inside i64"
)]
#[must_use]
pub(super) fn countdown(seconds_left: f64) -> String {
    let whole_seconds = ((seconds_left + ALMOST_A_SECOND).trunc() as i64).max(0);
    if whole_seconds < SECONDS_PER_HOUR {
        age::clock(whole_seconds)
    } else {
        left_text(whole_seconds as f64)
    }
}

#[must_use]
pub(super) fn timer_sub(due: f64, now: f64, here: &TimeZone) -> String {
    let at = instant_of_seconds(due)
        .map(|instant| hours_and_minutes(&instant.to_zoned(here.clone())))
        .unwrap_or_default();
    format!("{at} · {} left", countdown(due - now))
}

#[must_use]
pub(super) fn hero(today: Date) -> Hero {
    let week = today.iso_week_date().week();
    Hero {
        day: today.day().to_string(),
        weekday: today.strftime("%A").to_string(),
        month_and_week: format!("{} · Week {week}", today.strftime("%B")),
    }
}

#[must_use]
pub(super) fn day_title(day: Date, today: Date) -> String {
    match (day - today).get_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        _ => day.strftime(date_words::long_weekday_and_day()).to_string(),
    }
}
