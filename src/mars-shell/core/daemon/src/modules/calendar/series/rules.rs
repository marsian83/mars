use std::collections::BTreeMap;
use std::sync::OnceLock;

use jiff::civil::DateTime;
use regex::Regex;
use thiserror::Error;

use super::super::ical;
use super::super::ical::Component;
use super::super::ical::Moment;
use super::super::ical::Tz;
use super::super::rrule;
use super::super::rrule::RruleError;
use crate::util::py;

const RULE_PART_ORDER: [&str; 17] = [
    "RSCALE",
    "FREQ",
    "UNTIL",
    "COUNT",
    "INTERVAL",
    "BYSECOND",
    "BYMINUTE",
    "BYHOUR",
    "BYDAY",
    "BYWEEKDAY",
    "BYMONTHDAY",
    "BYYEARDAY",
    "BYWEEKNO",
    "BYMONTH",
    "BYSETPOS",
    "WKST",
    "SKIP",
];

const NUMBER_RULE_PARTS: [&str; 10] = [
    "COUNT",
    "INTERVAL",
    "BYSECOND",
    "BYMINUTE",
    "BYHOUR",
    "BYWEEKNO",
    "BYMONTHDAY",
    "BYYEARDAY",
    "BYSETPOS",
    "BYMONTH",
];

const DATE_LENGTH: usize = "YYYYMMDD".len();
const LOCAL_DATE_TIME_LENGTH: usize = "YYYYMMDDTHHMMSS".len();

pub(super) struct Rule {
    pub(super) rule: rrule::Rule,
    pub(super) until: Option<Moment>,
}

#[derive(Clone, Copy)]
pub(super) enum StartForm {
    Dates,
    Floating,
    Aware,
}

impl StartForm {
    fn is_aware(self) -> bool {
        matches!(self, StartForm::Aware)
    }
}

fn negative_count() -> &'static Regex {
    static NEGATIVE_COUNT: OnceLock<Regex> = OnceLock::new();
    NEGATIVE_COUNT.get_or_init(|| {
        Regex::new(r";COUNT=-\d+").expect("the negative COUNT pattern is a valid regex")
    })
}

fn canonical_rule(raw: &str) -> String {
    let mut parts: BTreeMap<String, String> = BTreeMap::new();
    for pair in raw.trim().split(';') {
        let mut name_and_value = pair.split('=');
        let (Some(name), Some(value), None) = (
            name_and_value.next(),
            name_and_value.next(),
            name_and_value.next(),
        ) else {
            continue;
        };
        let name = name.to_ascii_uppercase();
        let value = if NUMBER_RULE_PARTS.contains(&name.as_str()) {
            value
                .split(',')
                .map(|number| py::int(number).map_or_else(|| number.to_string(), |n| n.to_string()))
                .collect::<Vec<_>>()
                .join(",")
        } else {
            value.to_ascii_uppercase()
        };
        parts.insert(name, value);
    }
    let mut names: Vec<&String> = parts.keys().collect();
    names.sort_by_key(|name| {
        RULE_PART_ORDER
            .iter()
            .position(|known| known == name)
            .unwrap_or(RULE_PART_ORDER.len())
    });
    names
        .iter()
        .map(|name| format!("{name}={}", parts[*name]))
        .collect::<Vec<_>>()
        .join(";")
}

fn until_in(rule_text: &str) -> Option<Moment> {
    let value = rule_text.split(";UNTIL=").nth(1)?.split(';').next()?;
    let value = value.to_ascii_uppercase();
    if value.len() == DATE_LENGTH {
        return ical::date_or_time(&value, None);
    }
    let wall = ical::date_or_time(value.trim_end_matches('Z'), None)?.wall();
    Some(if value.ends_with('Z') {
        Moment::Aware(wall, Tz::utc())
    } else {
        Moment::Floating(wall)
    })
}

#[derive(Debug, Error)]
enum RuleError {
    #[error("RRULE UNTIL values must be specified in UTC when DTSTART is timezone-aware")]
    UntilNotUtc,
    #[error(transparent)]
    Rule(#[from] RruleError),
}

fn rule_with_start(rule_text: &str, start: DateTime, form: StartForm) -> Result<Rule, RuleError> {
    let rule_text = negative_count().replace_all(rule_text, "").to_string();
    let until = until_in(&rule_text);
    let mismatch = match &until {
        Some(Moment::Aware(..)) => !form.is_aware(),
        Some(Moment::Floating(_) | Moment::Date(_)) => form.is_aware(),
        None => false,
    };
    if mismatch {
        return Err(RuleError::UntilNotUtc);
    }
    Ok(Rule {
        rule: rrule::parse(&rule_text, start)?,
        until,
    })
}

fn with_until_repaired(rule_text: &str, form: StartForm) -> Option<String> {
    let (before, after) = rule_text.split_once(";UNTIL=")?;
    if after.contains(";UNTIL=") {
        return None;
    }
    let until_end = after.find(';').unwrap_or(after.len());
    let mut until: Vec<char> = after[..until_end].chars().collect();
    match form {
        StartForm::Dates => until.truncate(DATE_LENGTH),
        StartForm::Floating => {
            until.pop();
        }
        StartForm::Aware => {
            if until.len() == DATE_LENGTH {
                until.extend("T000000".chars());
            }
            if until.len() != LOCAL_DATE_TIME_LENGTH {
                return None;
            }
            until.push('Z');
        }
    }
    let until: String = until.into_iter().collect();
    Some(format!("{before}{};UNTIL={until}", &after[until_end..]))
}

pub(super) fn rules_of(component: &Component, start: &Moment, form: StartForm) -> Vec<Rule> {
    let mut texts: Vec<String> = component
        .all("RRULE")
        .map(|prop| canonical_rule(&prop.value))
        .collect();
    texts.sort();
    texts.dedup();
    texts
        .iter()
        .filter_map(|text| match rule_of(text, start.wall(), form) {
            Ok(rule) => Some(rule),
            Err(error) => {
                log::info!("calendar: a repeat this can't read, left out: {error}");
                None
            }
        })
        .collect()
}

fn rule_of(text: &str, start: DateTime, form: StartForm) -> Result<Rule, RuleError> {
    rule_with_start(text, start, form).or_else(|error| {
        with_until_repaired(text, form)
            .and_then(|repaired| rule_with_start(&repaired, start, form).ok())
            .ok_or(error)
    })
}
