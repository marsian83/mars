use std::str::FromStr;

use jiff::civil::DateTime;
use thiserror::Error;

use super::super::ical;
use super::rule::Freq;
use super::rule::Rule;
use super::rule::weekday;

#[derive(Debug, Error)]
pub(crate) enum RruleError {
    #[error("bad number {0:?}")]
    BadNumber(String),
    #[error("bad part {0:?}")]
    BadPart(String),
    #[error("bad INTERVAL")]
    BadInterval,
    #[error("bad COUNT")]
    BadCount,
    #[error("bad UNTIL")]
    BadUntil,
    #[error("bad WKST")]
    BadWkst,
    #[error("bad BYDAY {0:?}")]
    BadByday(String),
    #[error("no FREQ")]
    NoFreq,
    #[error("unknown parameter name {0:?}")]
    UnknownParameter(String),
    #[error("not built: {0}")]
    NotBuilt(String),
}

impl RruleError {
    #[must_use]
    pub(crate) fn is_not_built(&self) -> bool {
        matches!(self, RruleError::NotBuilt(_))
    }
}

fn weekday_number(name: &str) -> Option<i8> {
    Some(match name {
        "MO" => 0,
        "TU" => 1,
        "WE" => 2,
        "TH" => 3,
        "FR" => 4,
        "SA" => 5,
        "SU" => 6,
        _ => return None,
    })
}

fn numbers<N: FromStr>(value: &str) -> Result<Vec<N>, RruleError> {
    value
        .split(',')
        .map(|number| {
            number
                .trim()
                .parse::<N>()
                .map_err(|_| RruleError::BadNumber(number.to_string()))
        })
        .collect()
}

struct Parts {
    rule: Rule,
    freq: Option<Freq>,
    days: Vec<(i8, Option<i32>)>,
    has_weekday: bool,
    has_monthday: bool,
    has_yearday: bool,
}

pub(crate) fn parse(text: &str, dtstart: DateTime) -> Result<Rule, RruleError> {
    let text = text.trim();
    let text = text.strip_prefix("RRULE:").unwrap_or(text);
    let mut parts = Parts {
        rule: Rule::empty(),
        freq: None,
        days: Vec::new(),
        has_weekday: false,
        has_monthday: false,
        has_yearday: false,
    };
    for part in text.split(';') {
        let (name, value) = part
            .split_once('=')
            .ok_or_else(|| RruleError::BadPart(part.to_string()))?;
        parts.read(name, value.trim())?;
    }
    parts.into_rule(dtstart)
}

impl Parts {
    fn read(&mut self, name: &str, value: &str) -> Result<(), RruleError> {
        let rule = &mut self.rule;
        match name.trim().to_ascii_uppercase().as_str() {
            "FREQ" => self.freq = Some(freq(value)?),
            "INTERVAL" => {
                rule.interval = value
                    .parse::<i64>()
                    .map_err(|_| RruleError::BadInterval)?
                    .max(1);
            }
            "COUNT" => rule.count = Some(value.parse::<i64>().map_err(|_| RruleError::BadCount)?),
            "UNTIL" => {
                ical::date_or_time(value.trim_end_matches(['Z', 'z']), None)
                    .ok_or(RruleError::BadUntil)?;
            }
            "WKST" => {
                rule.wkst =
                    weekday_number(&value.to_ascii_uppercase()).ok_or(RruleError::BadWkst)?;
            }
            "BYMONTH" => rule.bymonth = numbers(value)?,
            "BYMONTHDAY" => {
                self.has_monthday = true;
                for day in numbers::<i8>(value)? {
                    if day > 0 {
                        rule.bymonthday.push(day);
                    } else if day < 0 {
                        rule.bynmonthday.push(day);
                    }
                }
            }
            "BYYEARDAY" => {
                self.has_yearday = true;
                rule.byyearday = numbers(value)?;
            }
            "BYDAY" => {
                self.has_weekday = true;
                for day in value.split(',') {
                    self.days.push(byday(day)?);
                }
            }
            "BYSETPOS" => rule.bysetpos = numbers(value)?,
            "BYHOUR" => rule.byhour = numbers(value)?,
            "BYMINUTE" => rule.byminute = numbers(value)?,
            "BYSECOND" => rule.bysecond = numbers(value)?,
            "BYWEEKNO" | "BYEASTER" => return Err(RruleError::NotBuilt(name.to_string())),
            other => return Err(RruleError::UnknownParameter(other.to_string())),
        }
        Ok(())
    }

    fn into_rule(self, dtstart: DateTime) -> Result<Rule, RruleError> {
        let mut rule = self.rule;
        rule.freq = self.freq.ok_or(RruleError::NoFreq)?;
        for (weekday, nth) in self.days {
            match nth {
                Some(nth) if rule.freq <= Freq::Monthly => rule.bynweekday.push((weekday, nth)),
                _ => {
                    if !rule.byweekday.contains(&weekday) {
                        rule.byweekday.push(weekday);
                    }
                }
            }
        }
        if !(self.has_monthday || self.has_yearday || self.has_weekday) {
            match rule.freq {
                Freq::Yearly => {
                    if rule.bymonth.is_empty() {
                        rule.bymonth = vec![dtstart.month()];
                    }
                    rule.bymonthday = vec![dtstart.day()];
                }
                Freq::Monthly => rule.bymonthday = vec![dtstart.day()],
                Freq::Weekly => rule.byweekday = vec![weekday(dtstart.date())],
                Freq::Daily => {}
            }
        }
        if rule.byhour.is_empty() {
            rule.byhour = vec![dtstart.hour()];
        }
        if rule.byminute.is_empty() {
            rule.byminute = vec![dtstart.minute()];
        }
        if rule.bysecond.is_empty() {
            rule.bysecond = vec![dtstart.second()];
        }
        Ok(rule)
    }
}

fn freq(value: &str) -> Result<Freq, RruleError> {
    Ok(match value.to_ascii_uppercase().as_str() {
        "YEARLY" => Freq::Yearly,
        "MONTHLY" => Freq::Monthly,
        "WEEKLY" => Freq::Weekly,
        "DAILY" => Freq::Daily,
        other => return Err(RruleError::NotBuilt(format!("FREQ={other}"))),
    })
}

fn byday(text: &str) -> Result<(i8, Option<i32>), RruleError> {
    let text = text.trim().to_ascii_uppercase();
    let (nth, name) = text.split_at(text.len().saturating_sub(2));
    let weekday = weekday_number(name).ok_or_else(|| RruleError::BadByday(text.clone()))?;
    let nth = if nth.is_empty() || nth == "+" {
        None
    } else {
        Some(
            nth.parse::<i32>()
                .map_err(|_| RruleError::BadByday(text.clone()))?,
        )
    };
    Ok((weekday, nth.filter(|nth| *nth != 0)))
}
