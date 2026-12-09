use jiff::Span;
use jiff::civil::Date;
use jiff::civil::DateTime;
use jiff::civil::Time;

use super::rule::Freq;
use super::rule::Rule;
use super::rule::weekday;

const DATEUTIL_MAX_YEAR: i16 = 9999;
const MAX_PERIODS: usize = 200_000;

fn add_days(day: Date, days: i64) -> Option<Date> {
    day.checked_add(Span::new().days(days)).ok()
}

fn days_from(first: Date, count: i16) -> Vec<Date> {
    (0..i64::from(count))
        .filter_map(|offset| add_days(first, offset))
        .collect()
}

fn period(rule: &Rule, cursor: Date) -> Vec<Date> {
    match rule.freq {
        Freq::Yearly => days_from(cursor.first_of_year(), cursor.days_in_year()),
        Freq::Monthly => days_from(cursor.first_of_month(), i16::from(cursor.days_in_month())),
        Freq::Weekly => {
            let mut days = vec![cursor];
            let mut day = cursor;
            for _ in 0..6 {
                let Some(next) = add_days(day, 1) else { break };
                if weekday(next) == rule.wkst {
                    break;
                }
                days.push(next);
                day = next;
            }
            days
        }
        Freq::Daily => vec![cursor],
    }
}

fn nth_weekday_ranges(rule: &Rule, cursor: Date) -> Vec<(Date, Date)> {
    match rule.freq {
        Freq::Yearly if !rule.bymonth.is_empty() => rule
            .bymonth
            .iter()
            .filter_map(|month| Date::new(cursor.year(), *month, 1).ok())
            .map(|first| (first, first.last_of_month()))
            .collect(),
        Freq::Yearly => vec![(cursor.first_of_year(), cursor.last_of_year())],
        Freq::Monthly => vec![(cursor.first_of_month(), cursor.last_of_month())],
        Freq::Weekly | Freq::Daily => vec![],
    }
}

fn nth_weekday(first: Date, last: Date, weekday_wanted: i8, nth: i32) -> Option<Date> {
    let day = if nth < 0 {
        let week = add_days(last, (i64::from(nth) + 1) * 7)?;
        add_days(
            week,
            -i64::from((weekday(week) - weekday_wanted).rem_euclid(7)),
        )
    } else {
        let week = add_days(first, (i64::from(nth) - 1) * 7)?;
        add_days(
            week,
            i64::from((7 - weekday(week) + weekday_wanted).rem_euclid(7)),
        )
    };
    day.filter(|day| *day >= first && *day <= last)
}

fn nth_days(rule: &Rule, cursor: Date) -> Vec<Date> {
    let mut days = Vec::new();
    for (first, last) in nth_weekday_ranges(rule, cursor) {
        for (weekday_wanted, nth) in &rule.bynweekday {
            days.extend(nth_weekday(first, last, *weekday_wanted, *nth));
        }
    }
    days
}

fn keep(rule: &Rule, day: Date, nth: &[Date]) -> bool {
    if !rule.bymonth.is_empty() && !rule.bymonth.contains(&day.month()) {
        return false;
    }
    if !rule.byweekday.is_empty() && !rule.byweekday.contains(&weekday(day)) {
        return false;
    }
    if !rule.bynweekday.is_empty() && !nth.contains(&day) {
        return false;
    }
    if !rule.bymonthday.is_empty() || !rule.bynmonthday.is_empty() {
        let from_end = day.day() - day.days_in_month() - 1;
        if !rule.bymonthday.contains(&day.day()) && !rule.bynmonthday.contains(&from_end) {
            return false;
        }
    }
    if !rule.byyearday.is_empty() {
        let yearday = day.day_of_year();
        let from_end = yearday - day.days_in_year() - 1;
        if !rule.byyearday.contains(&yearday) && !rule.byyearday.contains(&from_end) {
            return false;
        }
    }
    true
}

fn next_cursor(rule: &Rule, cursor: Date) -> Option<Date> {
    match rule.freq {
        Freq::Yearly => {
            let years = i16::try_from(rule.interval).ok()?;
            Date::new(cursor.year().checked_add(years)?, 1, 1).ok()
        }
        Freq::Monthly => cursor
            .first_of_month()
            .checked_add(Span::new().months(rule.interval))
            .ok(),
        Freq::Weekly => {
            let weekday = i64::from(weekday(cursor));
            let wkst = i64::from(rule.wkst);
            let back = if wkst > weekday {
                weekday + 1 + (6 - wkst)
            } else {
                weekday - wkst
            };
            add_days(cursor, -back + rule.interval * 7)
        }
        Freq::Daily => add_days(cursor, rule.interval),
    }
}

fn times_of_day(rule: &Rule) -> Vec<Time> {
    let mut times: Vec<Time> = Vec::new();
    for hour in &rule.byhour {
        for minute in &rule.byminute {
            for second in &rule.bysecond {
                if let Ok(time) = Time::new(*hour, *minute, *second, 0) {
                    times.push(time);
                }
            }
        }
    }
    times.sort();
    times
}

fn set_positions(rule: &Rule, all: &[DateTime]) -> Vec<DateTime> {
    let mut picked: Vec<DateTime> = Vec::new();
    for position in &rule.bysetpos {
        let index = if *position > 0 {
            usize::try_from(*position - 1).ok()
        } else {
            usize::try_from(position.unsigned_abs())
                .ok()
                .and_then(|back| all.len().checked_sub(back))
        };
        if let Some(instant) = index.and_then(|index| all.get(index))
            && !picked.contains(instant)
        {
            picked.push(*instant);
        }
    }
    picked.sort();
    picked
}

fn period_instants(rule: &Rule, cursor: Date, times: &[Time]) -> Vec<DateTime> {
    let nth = if rule.bynweekday.is_empty() {
        Vec::new()
    } else {
        nth_days(rule, cursor)
    };
    let instants: Vec<DateTime> = period(rule, cursor)
        .into_iter()
        .filter(|day| keep(rule, *day, &nth))
        .flat_map(|day| times.iter().map(move |time| day.to_datetime(*time)))
        .collect();
    if rule.bysetpos.is_empty() {
        instants
    } else {
        set_positions(rule, &instants)
    }
}

pub(crate) fn expand(
    rule: &Rule,
    dtstart: DateTime,
    before: &dyn Fn(DateTime) -> bool,
    past_until: &dyn Fn(DateTime) -> bool,
) -> Vec<DateTime> {
    let times = times_of_day(rule);
    let mut found = Vec::new();
    let mut count = 0;
    let mut cursor = dtstart.date();
    for _ in 0..MAX_PERIODS {
        for instant in period_instants(rule, cursor, &times) {
            if past_until(instant) {
                return found;
            }
            if instant < dtstart {
                continue;
            }
            if !before(instant) {
                return found;
            }
            found.push(instant);
            count += 1;
            if rule.count.is_some_and(|wanted| count >= wanted) {
                return found;
            }
        }
        match next_cursor(rule, cursor) {
            Some(next) if next.year() < DATEUTIL_MAX_YEAR => cursor = next,
            _ => return found,
        }
    }
    found
}
