use std::str::FromStr;

use jiff::civil::Date;
use jiff::civil::DateTime;
use jiff::civil::Time;

use super::content::Prop;
use super::zones::Tz;
use super::zones::Zones;

pub(crate) const SECONDS_PER_DAY: i64 = 86_400;

#[derive(Clone, Debug)]
pub(crate) enum Moment {
    Date(Date),
    Floating(DateTime),
    Aware(DateTime, Tz),
}

impl Moment {
    #[must_use]
    pub(crate) fn is_date(&self) -> bool {
        matches!(self, Moment::Date(_))
    }

    #[must_use]
    pub(crate) fn wall(&self) -> DateTime {
        match self {
            Moment::Date(day) => day.to_datetime(Time::midnight()),
            Moment::Floating(wall) | Moment::Aware(wall, _) => *wall,
        }
    }

    #[must_use]
    pub(crate) fn tz(&self) -> Option<&Tz> {
        match self {
            Moment::Aware(_, zone) => Some(zone),
            Moment::Date(_) | Moment::Floating(_) => None,
        }
    }
}

fn digits<N: FromStr>(text: &str) -> Option<N> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn yyyymmdd(text: &str) -> Option<Date> {
    Date::new(
        digits(text.get(0..4)?)?,
        digits(text.get(4..6)?)?,
        digits(text.get(6..8)?)?,
    )
    .ok()
}

#[must_use]
pub(crate) fn date_or_time(value: &str, tz: Option<&Tz>) -> Option<Moment> {
    let value = value.trim();
    if value.len() == 8 {
        return Some(Moment::Date(yyyymmdd(value)?));
    }
    let (body, utc) = match value.strip_suffix(['Z', 'z']) {
        Some(body) => (body, true),
        None => (value, false),
    };
    if body.len() < 15 || body.as_bytes()[8] != b'T' {
        return None;
    }
    let wall = yyyymmdd(body)?.at(
        digits(body.get(9..11)?)?,
        digits(body.get(11..13)?)?,
        digits(body.get(13..15)?)?,
        0,
    );
    if utc {
        return Some(Moment::Aware(wall, Tz::utc()));
    }
    Some(match tz {
        Some(zone) => Moment::Aware(wall, zone.clone()),
        None => Moment::Floating(wall),
    })
}

#[must_use]
pub(crate) fn date_value(prop: &Prop, zones: &Zones) -> Option<Moment> {
    let tz = prop.param("TZID").and_then(|id| zones.get(id));
    date_or_time(&prop.value, tz.as_ref())
}

#[must_use]
pub(crate) fn date_values(prop: &Prop, zones: &Zones) -> Vec<(Moment, Option<Length>)> {
    let tz = prop.param("TZID").and_then(|id| zones.get(id));
    prop.value
        .split(',')
        .filter_map(|value| {
            let value = value.trim();
            let Some((start, end)) = value.split_once('/') else {
                return Some((date_or_time(value, tz.as_ref())?, None));
            };
            let start = date_or_time(start, tz.as_ref())?;
            let length = match duration(end) {
                Some(span) => Length::Span(span),
                None => Length::Until(date_or_time(end, tz.as_ref())?),
            };
            Some((start, Some(length)))
        })
        .collect()
}

#[derive(Clone, Debug)]
pub(crate) enum Length {
    Span(TimeDelta),
    Until(Moment),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TimeDelta {
    pub seconds: i64,
}

impl TimeDelta {
    pub(crate) const DAY: TimeDelta = TimeDelta {
        seconds: SECONDS_PER_DAY,
    };

    #[must_use]
    pub(crate) fn days(self) -> i64 {
        self.seconds.div_euclid(SECONDS_PER_DAY)
    }

    #[must_use]
    pub(crate) fn seconds_part(self) -> i64 {
        self.seconds.rem_euclid(SECONDS_PER_DAY)
    }
}

#[must_use]
pub(crate) fn duration(value: &str) -> Option<TimeDelta> {
    let value = value.trim();
    let (negative, rest) = match value.as_bytes().first()? {
        b'-' => (true, &value[1..]),
        b'+' => (false, &value[1..]),
        _ => (false, value),
    };
    let rest = rest.strip_prefix(['P', 'p'])?;
    let mut seconds: i64 = 0;
    let mut number = String::new();
    let mut in_time = false;
    let mut any_unit = false;
    for character in rest.chars() {
        match character.to_ascii_uppercase() {
            '0'..='9' => number.push(character),
            'T' => in_time = true,
            unit @ ('W' | 'D' | 'H' | 'M' | 'S') => {
                let count: i64 = number.parse().ok()?;
                number.clear();
                any_unit = true;
                seconds += count * unit_seconds(unit, in_time)?;
            }
            _ => return None,
        }
    }
    if !any_unit || !number.is_empty() {
        return None;
    }
    Some(TimeDelta {
        seconds: if negative { -seconds } else { seconds },
    })
}

fn unit_seconds(unit: char, in_time: bool) -> Option<i64> {
    Some(match (unit, in_time) {
        ('W', false) => 7 * SECONDS_PER_DAY,
        ('D', false) => SECONDS_PER_DAY,
        ('H', true) => 3600,
        ('M', true) => 60,
        ('S', true) => 1,
        _ => return None,
    })
}
