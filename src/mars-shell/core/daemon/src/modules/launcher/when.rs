use std::sync::LazyLock;

use jiff::Span;
use jiff::Timestamp;
use jiff::Zoned;
use jiff::civil::Date;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use regex::Regex;

use crate::modules::launcher::text::lower;
use crate::modules::launcher::text::split;
use crate::util::date_words;
use crate::util::py;

const MINUTE_S: f64 = 60.0;
const HOUR_S: f64 = 3600.0;
const DAY_S: f64 = 86400.0;
const MINUTES_PER_DAY: i64 = 1440;
const MINUTES_PER_HOUR: i64 = 60;
const SECONDS_PER_MINUTE: i64 = 60;
const SECONDS_PER_HOUR: i64 = 3600;
const MINUTES_AND_SECONDS_BELOW: i64 = 600;

const UNITS: [(&str, f64); 18] = [
    ("s", 1.0),
    ("sec", 1.0),
    ("secs", 1.0),
    ("second", 1.0),
    ("seconds", 1.0),
    ("m", MINUTE_S),
    ("min", MINUTE_S),
    ("mins", MINUTE_S),
    ("minute", MINUTE_S),
    ("minutes", MINUTE_S),
    ("h", HOUR_S),
    ("hr", HOUR_S),
    ("hrs", HOUR_S),
    ("hour", HOUR_S),
    ("hours", HOUR_S),
    ("d", DAY_S),
    ("day", DAY_S),
    ("days", DAY_S),
];
static COMPACT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]+(?:\.[0-9]+)?)([a-z]+)$").expect("the compact length pattern is valid")
});
static HOURS_MINUTES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]+)h([0-9]+)m?$").expect("the hours-and-minutes pattern is valid")
});
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[0-9]+(?:\.[0-9]+)?$").expect("the number pattern is a valid regex")
});
static CLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]{1,2})(?:[:.]([0-9]{2}))?(am|pm|a|p)?$")
        .expect("the clock pattern is a valid regex")
});
const WORD_NUMBERS: [(&str, f64); 5] = [
    ("a", 1.0),
    ("an", 1.0),
    ("one", 1.0),
    ("half", 0.5),
    ("quarter", 0.25),
];
const QUARTER: f64 = 0.25;
const AMOUNT_GLUE: [&str; 4] = ["a", "an", "of", "quarter"];
const TRIGGERS: [(&str, Kind); 7] = [
    ("timer", Kind::Timer),
    ("timers", Kind::Timer),
    ("countdown", Kind::Timer),
    ("remind", Kind::Reminder),
    ("reminder", Kind::Reminder),
    ("alarm", Kind::Alarm),
    ("wake", Kind::Alarm),
];
const AFTER_TRIGGER: [&str; 2] = ["me", "up"];
const DAYS: [(&str, i64); 5] = [
    ("today", 0),
    ("tonight", 0),
    ("tomorrow", 1),
    ("tmrw", 1),
    ("tmr", 1),
];
const WEEKDAYS: [&str; 7] = [
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];
const DAYS_PER_WEEK: i64 = 7;
const PARTS: [(&str, i64); 5] = [
    ("morning", 9),
    ("afternoon", 14),
    ("evening", 18),
    ("tonight", 20),
    ("night", 20),
];
const PM_PARTS: [&str; 4] = ["afternoon", "evening", "tonight", "night"];
const NIGHT_PARTS: [&str; 3] = ["evening", "tonight", "night"];
const NAMED: [(&str, (i64, i64)); 3] =
    [("noon", (12, 0)), ("midday", (12, 0)), ("midnight", (0, 0))];
const BEFORE_LENGTH: [&str; 3] = ["in", "for", "after"];
const BEFORE_TIME: [&str; 5] = ["at", "by", "on", "this", "next"];
const BEFORE_BARE_HOUR: [&str; 2] = ["at", "by"];
const HALF_WORDS: [&str; 4] = ["am", "pm", "a.m.", "p.m."];
const GLUE: [&str; 13] = [
    "to", "about", "that", "for", "at", "in", "on", "and", "a", "an", "set", "the", "me",
];
const PUNCTUATION: [char; 4] = [',', '.', '!', '?'];
const EARLY: i64 = 7;
const DEFAULT_HOUR: i64 = 9;
const NOON: i64 = 12;
const NEXT_MIDNIGHT: i64 = 24;
const FURTHEST_S: f64 = 366.0 * DAY_S;
const MICROSECONDS_PER_SECOND: f64 = 1e6;

fn get<T: Copy>(table: &[(&str, T)], key: &str) -> Option<T> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn unit(word: &str) -> Option<f64> {
    if word.is_empty() {
        None
    } else {
        get(&UNITS, word)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Timer,
    Reminder,
    Alarm,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Timer => "timer",
            Kind::Reminder => "reminder",
            Kind::Alarm => "alarm",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct When {
    pub due: f64,
    pub kind: &'static str,
    pub label: String,
    pub length: f64,
    pub asked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Half {
    Am,
    Pm,
    TwentyFour,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Clock {
    hour: i64,
    minute: i64,
    half: Option<Half>,
}

#[derive(Default)]
struct Reading {
    used: Vec<bool>,
    trigger: Option<Kind>,
    length_s: f64,
    clock: Option<Clock>,
    day: Option<i64>,
    weekday: Option<i64>,
    part: Option<&'static str>,
}

#[must_use]
pub(super) fn read(text: &str, now: f64, tz: &TimeZone) -> Option<When> {
    let raw = split(text);
    let words: Vec<String> = raw
        .iter()
        .map(|w| lower(w).trim_matches(PUNCTUATION).to_string())
        .collect();
    let mut reading = Reading::of(&words);
    reading.read_bare_number(&words);
    let (due, kind) = reading.due(now, tz)?;
    if !(now < due && due <= now + FURTHEST_S) {
        return None;
    }
    Some(When {
        due,
        kind: kind.as_str(),
        label: label(&raw, &reading.used),
        length: reading.length_s,
        asked: reading.trigger.is_some(),
    })
}

fn preceded_by(words: &[String], i: usize, set: &[&str]) -> bool {
    i > 0 && set.contains(&words[i - 1].as_str())
}

impl Reading {
    fn of(words: &[String]) -> Reading {
        let mut reading = Reading {
            used: vec![false; words.len()],
            ..Reading::default()
        };
        let any_day = words
            .iter()
            .any(|w| get(&DAYS, w).is_some() || WEEKDAYS.contains(&w.as_str()));
        let mut i = 0;
        while i < words.len() {
            i = reading.read_at(words, i, any_day) + 1;
        }
        reading
    }

    fn mark(&mut self, first: usize, count: usize) {
        for used in &mut self.used[first..first + count] {
            *used = true;
        }
    }

    fn mark_preceding(&mut self, words: &[String], i: usize, set: &[&str]) {
        if preceded_by(words, i, set) {
            self.used[i - 1] = true;
        }
    }

    fn read_at(&mut self, words: &[String], i: usize, any_day: bool) -> usize {
        let word = words[i].as_str();
        if let Some(kind) = get(&TRIGGERS, word).filter(|_| self.trigger.is_none()) {
            self.trigger = Some(kind);
            self.used[i] = true;
            let mut last = i;
            while last + 1 < words.len() && AFTER_TRIGGER.contains(&words[last + 1].as_str()) {
                last += 1;
                self.used[last] = true;
            }
            return last;
        }
        if let Some((seconds, taken)) = read_length(words, i) {
            self.length_s += seconds;
            self.mark(i, taken);
            self.mark_preceding(words, i, &BEFORE_LENGTH);
            return i + taken - 1;
        }
        if let Some((clock, taken)) = read_clock(words, i) {
            self.clock = Some(clock);
            self.mark(i, taken);
            self.mark_preceding(words, i, &BEFORE_TIME);
            return i + taken - 1;
        }
        if get(&DAYS, word).is_some() || WEEKDAYS.contains(&word) {
            self.read_day(word);
            self.used[i] = true;
            self.mark_preceding(words, i, &BEFORE_TIME);
            return i;
        }
        let dated = self.day.is_some() || self.weekday.is_some() || self.trigger.is_some();
        if let Some(part) = PARTS.iter().map(|(k, _)| *k).find(|k| *k == word)
            && (dated || any_day)
        {
            self.part = Some(part);
            self.used[i] = true;
            self.mark_preceding(words, i, &["this"]);
        }
        i
    }

    fn read_day(&mut self, word: &str) {
        match get(&DAYS, word) {
            Some(offset) => self.day = Some(offset),
            None => {
                self.weekday = WEEKDAYS
                    .iter()
                    .position(|w| *w == word)
                    .and_then(|p| i64::try_from(p).ok());
            }
        }
        if word == "tonight" {
            self.part = Some("tonight");
        }
    }

    fn read_bare_number(&mut self, words: &[String]) {
        if self.length_s != 0.0 || self.clock.is_some() {
            return;
        }
        match self.trigger {
            Some(Kind::Timer) => self.read_bare_minutes(words),
            Some(Kind::Alarm) => self.read_bare_hour(words),
            Some(Kind::Reminder) | None => {}
        }
    }

    fn read_bare_minutes(&mut self, words: &[String]) {
        let Some(k) = (0..words.len()).find(|&k| !self.used[k] && NUMBER.is_match(&words[k]))
        else {
            return;
        };
        if let Ok(minutes) = words[k].parse::<f64>() {
            self.length_s = minutes * MINUTE_S;
            self.used[k] = true;
        }
    }

    fn read_bare_hour(&mut self, words: &[String]) {
        for (k, word) in words.iter().enumerate() {
            if self.used[k] {
                continue;
            }
            if let Some((clock, _)) = read_clock(&["at".to_string(), word.clone()], 1) {
                self.clock = Some(clock);
                self.used[k] = true;
                return;
            }
        }
    }

    fn timed(&self) -> bool {
        self.clock.is_some() || self.day.is_some() || self.weekday.is_some() || self.part.is_some()
    }

    fn due(&self, now: f64, tz: &TimeZone) -> Option<(f64, Kind)> {
        let timed = self.timed();
        if self.length_s != 0.0 && timed {
            return None;
        }
        if self.length_s != 0.0 {
            let kind = match self.trigger {
                Some(kind @ (Kind::Reminder | Kind::Alarm)) => kind,
                _ => Kind::Timer,
            };
            return Some((now + self.length_s, kind));
        }
        if timed && (self.clock.is_some() || self.trigger.is_some()) {
            let kind = match self.trigger {
                Some(kind @ (Kind::Reminder | Kind::Alarm)) => kind,
                _ => Kind::Reminder,
            };
            return Some((self.due_at(now, tz)?, kind));
        }
        None
    }

    fn due_at(&self, now: f64, tz: &TimeZone) -> Option<f64> {
        let today = local_midnight(now, tz)?;
        let clock = self.clock.unwrap_or(Clock {
            hour: self
                .part
                .and_then(|p| get(&PARTS, p))
                .unwrap_or(DEFAULT_HOUR),
            minute: 0,
            half: Some(Half::TwentyFour),
        });
        let mut hours = self.candidate_hours(clock);
        hours.sort_unstable();
        for day in self.candidate_days(today.date()) {
            for &hour in &hours {
                let span = Span::new().days(day).hours(hour).minutes(clock.minute);
                let due = epoch(today.checked_add(span).ok()?, tz)?;
                if due > now {
                    return Some(due);
                }
            }
        }
        None
    }

    #[expect(
        clippy::match_same_arms,
        reason = "arms with the same hours are separate cases, kept in their order of precedence"
    )]
    fn candidate_hours(&self, clock: Clock) -> Vec<i64> {
        let hour = clock.hour;
        let twelve = hour % 12;
        match (clock.half, self.part) {
            (Some(Half::TwentyFour), _) => vec![hour],
            (Some(Half::Am), _) => vec![twelve],
            (Some(Half::Pm), _) => vec![twelve + 12],
            (None, Some(part)) if hour == NOON && NIGHT_PARTS.contains(&part) => {
                vec![NEXT_MIDNIGHT]
            }
            (None, Some(part)) if PM_PARTS.contains(&part) => vec![twelve + 12],
            (None, Some(_)) => vec![twelve],
            (None, None) if hour == NOON => vec![NOON],
            (None, None) if self.trigger == Some(Kind::Alarm) => vec![twelve],
            (None, None) if hour < EARLY => vec![twelve + 12],
            (None, None) if self.weekday.is_some() || self.day.is_some_and(|d| d != 0) => {
                vec![twelve]
            }
            (None, None) => vec![twelve, twelve + 12],
        }
    }

    fn candidate_days(&self, today: Date) -> Vec<i64> {
        if let Some(weekday) = self.weekday {
            let offset = (weekday - i64::from(today.weekday().to_monday_zero_offset()))
                .rem_euclid(DAYS_PER_WEEK);
            return vec![offset, offset + DAYS_PER_WEEK];
        }
        match self.day {
            Some(day) => vec![day],
            None => vec![0, 1],
        }
    }
}

fn read_length(words: &[String], i: usize) -> Option<(f64, usize)> {
    let word = words[i].as_str();
    let next = words.get(i + 1).map_or("", String::as_str);
    if let Some(m) = HOURS_MINUTES.captures(word) {
        let seconds = m[1].parse::<f64>().ok()? * HOUR_S + m[2].parse::<f64>().ok()? * MINUTE_S;
        return Some((seconds, 1));
    }
    if let Some(m) = COMPACT.captures(word)
        && let Some(seconds_each) = unit(&m[2])
    {
        return Some((m[1].parse::<f64>().ok()? * seconds_each, 1));
    }
    if NUMBER.is_match(word)
        && let Some(seconds_each) = unit(next)
    {
        return Some((word.parse::<f64>().ok()? * seconds_each, 2));
    }
    let mut amount = get(&WORD_NUMBERS, word)?;
    let mut k = i + 1;
    while k < words.len() && AMOUNT_GLUE.contains(&words[k].as_str()) {
        if words[k] == "quarter" {
            amount *= QUARTER;
        }
        k += 1;
    }
    let seconds_each = words
        .get(k)
        .filter(|w| w.chars().count() > 1)
        .and_then(|w| unit(w))?;
    Some((amount * seconds_each, k - i + 1))
}

fn read_clock(words: &[String], i: usize) -> Option<(Clock, usize)> {
    let word = words[i].as_str();
    if let Some((hour, minute)) = get(&NAMED, word) {
        let half = Some(Half::TwentyFour);
        return Some((Clock { hour, minute, half }, 1));
    }
    let m = CLOCK.captures(word)?;
    let hour: i64 = m[1].parse().ok()?;
    let minute: i64 = m.get(2).map_or(Some(0), |x| x.as_str().parse().ok())?;
    let mut half_word: Option<&str> = m.get(3).map(|x| x.as_str());
    let mut taken = 1;
    let next = words.get(i + 1).map_or("", String::as_str);
    if half_word.is_none() && HALF_WORDS.contains(&next) {
        half_word = Some(next);
        taken = 2;
    }
    if half_word.is_none() && m.get(2).is_none() && !preceded_by(words, i, &BEFORE_BARE_HOUR) {
        return None;
    }
    if hour > 23 || minute > 59 || (half_word.is_some() && !(1..=12).contains(&hour)) {
        return None;
    }
    let half = match half_word {
        Some("a" | "a.m." | "am") => Some(Half::Am),
        Some(_) => Some(Half::Pm),
        None if hour >= 13 || m[1].starts_with('0') => Some(Half::TwentyFour),
        None => None,
    };
    Some((Clock { hour, minute, half }, taken))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a rounded count of microseconds since 1970 is far inside i64"
)]
fn timestamp(seconds: f64) -> Option<Timestamp> {
    Timestamp::from_microsecond((seconds * MICROSECONDS_PER_SECOND).round() as i64).ok()
}

fn zoned(seconds: f64, tz: &TimeZone) -> Option<Zoned> {
    Some(timestamp(seconds)?.to_zoned(tz.clone()))
}

fn local_midnight(now: f64, tz: &TimeZone) -> Option<DateTime> {
    Some(zoned(now, tz)?.date().at(0, 0, 0, 0))
}

fn epoch(local: DateTime, tz: &TimeZone) -> Option<f64> {
    let zoned = local.to_zoned(tz.clone()).ok()?;
    Some(zoned.timestamp().as_microsecond() as f64 / MICROSECONDS_PER_SECOND)
}

fn is_glue(word: &str) -> bool {
    GLUE.contains(&lower(word).as_str())
}

fn label(raw: &[&str], used: &[bool]) -> String {
    let left: Vec<&str> = raw
        .iter()
        .zip(used)
        .filter(|(_, used)| !**used)
        .map(|(w, _)| w.trim_matches(PUNCTUATION))
        .collect();
    let first = left.iter().position(|w| !is_glue(w)).unwrap_or(left.len());
    let end = left
        .iter()
        .rposition(|w| !is_glue(w))
        .map_or(first, |last| last + 1);
    py::upper_first(&left[first..end.max(first)].join(" "))
}

#[must_use]
pub(super) fn length_text(secs: f64) -> String {
    let secs = py::round(secs);
    if secs < SECONDS_PER_MINUTE {
        return format!("{secs} s");
    }
    if secs < SECONDS_PER_HOUR && secs % SECONDS_PER_MINUTE != 0 {
        return if secs < MINUTES_AND_SECONDS_BELOW {
            format!(
                "{} min {} s",
                secs.div_euclid(SECONDS_PER_MINUTE),
                secs.rem_euclid(SECONDS_PER_MINUTE)
            )
        } else {
            format!("{} min", py::round(secs as f64 / MINUTE_S))
        };
    }
    let minutes = py::round(secs as f64 / MINUTE_S);
    let (days, rest) = (
        minutes.div_euclid(MINUTES_PER_DAY),
        minutes.rem_euclid(MINUTES_PER_DAY),
    );
    let (hours, minutes) = (
        rest.div_euclid(MINUTES_PER_HOUR),
        rest.rem_euclid(MINUTES_PER_HOUR),
    );
    let mut parts = Vec::new();
    if days != 0 {
        parts.push(format!("{days} d"));
    }
    if hours != 0 {
        parts.push(format!("{hours} h"));
    }
    if minutes != 0 && days == 0 {
        parts.push(format!("{minutes} min"));
    }
    if parts.is_empty() {
        "0 min".into()
    } else {
        parts.join(" ")
    }
}

#[must_use]
pub fn left_text(secs: f64) -> String {
    if secs < MINUTE_S {
        return length_text(secs);
    }
    let started_minute = if secs % MINUTE_S > 0.0 { 1.0 } else { 0.0 };
    length_text(((secs / MINUTE_S).floor() + started_minute) * MINUTE_S)
}

#[must_use]
pub(super) fn day_text(t: f64, now: f64, tz: &TimeZone) -> String {
    let (Some(then), Some(today)) = (zoned(t, tz), zoned(now, tz)) else {
        return String::new();
    };
    let clock = then.strftime(date_words::time()).to_string();
    match days_between(today.date(), then.date()) {
        0 => format!("Today at {clock}"),
        1 => format!("Tomorrow at {clock}"),
        d if d < DAYS_PER_WEEK => format!("{} at {clock}", then.strftime("%A")),
        _ => format!(
            "{} at {clock}",
            then.strftime(date_words::weekday_and_day())
        ),
    }
}

fn days_between(a: Date, b: Date) -> i64 {
    b.since(a).map_or(0, |span| i64::from(span.get_days()))
}

#[must_use]
pub(super) fn rings_text(due: f64, now: f64, tz: &TimeZone) -> String {
    let text = day_text(due, now, tz);
    text.strip_prefix("Today ")
        .map(String::from)
        .unwrap_or(text)
        .replace("Tomorrow", "tomorrow")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn due(text: &str, now: &str) -> String {
        let now: Timestamp = now.parse().unwrap();
        let asked = read(text, now.as_second() as f64, &TimeZone::UTC).unwrap();
        timestamp(asked.due).unwrap().to_string()
    }

    #[test]
    fn twelve_at_night_is_the_midnight_that_ends_the_day() {
        for now in ["2026-11-16T09:00:00Z", "2026-11-16T15:00:00Z"] {
            for text in [
                "remind me tonight at 12 to lock up",
                "remind me at 12 at night to lock up",
                "remind me this evening at 12 to lock up",
            ] {
                assert_eq!(due(text, now), "2026-11-17T00:00:00Z", "{text}");
            }
        }
        let morning = "2026-11-16T09:00:00Z";
        assert_eq!(
            due("remind me tonight at 12:30 to lock up", morning),
            "2026-11-17T00:30:00Z"
        );
        assert_eq!(
            due("remind me tomorrow night at 12 to lock up", morning),
            "2026-11-18T00:00:00Z"
        );
    }

    #[test]
    fn twelve_in_the_afternoon_is_noon() {
        assert_eq!(
            due(
                "remind me tomorrow afternoon at 12 to eat",
                "2026-11-16T09:00:00Z"
            ),
            "2026-11-17T12:00:00Z"
        );
    }
}
