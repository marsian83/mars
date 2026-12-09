use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::HashSet;

use jiff::civil::Date;
use jiff::civil::DateTime;

use super::super::ical::Length;
use super::super::ical::Moment;
use super::super::ical::TimeDelta;
use super::super::ical::Tz;
use super::super::rrule;
use super::adapter::EventAdapter;
use super::adapter::TimeReader;
use super::moment_math::compare;
use super::moment_math::difference;
use super::moment_math::is_later;
use super::moment_math::recurrence_ids;
use super::moment_math::to_datetime;
use super::rules::Rule;
use super::rules::SeriesError;
use super::rules::StartForm;
use super::rules::rules_of;

pub(super) struct RuleSet {
    start: Moment,
    zone: Option<Tz>,
    original_dates: bool,
    excluded_dates: HashSet<Date>,
    excluded_ids: HashSet<DateTime>,
    rdates: Vec<Moment>,
    replaced_lengths: HashMap<DateTime, TimeDelta>,
    rules: Vec<Rule>,
    pub(super) sequence: i64,
}

impl RuleSet {
    pub(super) fn new(core: &EventAdapter, reader: &TimeReader) -> Result<RuleSet, SeriesError> {
        let exdates: Vec<Moment> = reader
            .moments(core.component, "EXDATE")
            .into_iter()
            .map(|(moment, _)| moment)
            .collect();
        let mut rdates = Vec::new();
        let mut replaced_lengths = HashMap::new();
        for (rdate, length) in reader.moments(core.component, "RDATE") {
            if let Some(length) = length {
                let length = match length {
                    Length::Span(span) => span,
                    Length::Until(until) => difference(&until, &rdate),
                };
                for id in recurrence_ids(&rdate) {
                    replaced_lengths.insert(id, length);
                }
            }
            rdates.push(rdate);
        }
        let all: Vec<&Moment> = [&core.start, &core.end]
            .into_iter()
            .chain(&exdates)
            .chain(&rdates)
            .collect();
        let zone = all.iter().find_map(|moment| moment.tz()).cloned();
        let start = to_datetime(&core.start, zone.as_ref());
        let form = if all.iter().all(|moment| moment.is_date()) {
            StartForm::Dates
        } else if start.tz().is_some() {
            StartForm::Aware
        } else {
            StartForm::Floating
        };
        let (excluded_dates, excluded_ids) = exclusions(&exdates, zone.as_ref());
        Ok(RuleSet {
            rules: rules_of(core.component, &start, form)?,
            rdates: rdates
                .iter()
                .map(|rdate| to_datetime(rdate, zone.as_ref()))
                .collect(),
            start,
            zone,
            original_dates: core.start.is_date() && core.end.is_date(),
            excluded_dates,
            excluded_ids,
            replaced_lengths,
            sequence: core.sequence,
        })
    }

    pub(super) fn starts_between(&self, from: &Moment, to: &Moment) -> Vec<Moment> {
        let from = to_datetime(from, self.zone.as_ref());
        let to = to_datetime(to, self.zone.as_ref());
        let mut starts: Vec<Moment> = self
            .set_starts()
            .into_iter()
            .filter(|start| {
                compare(start, &from) != Ordering::Less && compare(start, &to) != Ordering::Greater
            })
            .collect();
        for rule in &self.rules {
            starts.extend(self.rule_starts(rule, &from, &to));
        }
        starts
    }

    fn set_starts(&self) -> Vec<Moment> {
        let last_until = self
            .rules
            .iter()
            .filter_map(|rule| rule.until.as_ref())
            .fold(None::<&Moment>, |last, until| match last {
                Some(last) if !is_later(until, last) => Some(last),
                _ => Some(until),
            });
        let mut starts: Vec<Moment> = self.rdates.clone();
        if last_until.is_none_or(|until| !is_later(&self.start, until)) {
            starts.push(self.start.clone());
        }
        starts.sort_by(compare);
        starts.dedup_by(|a, b| compare(a, b) == Ordering::Equal);
        starts
    }

    fn rule_starts(&self, rule: &Rule, from: &Moment, to: &Moment) -> Vec<Moment> {
        let zone = self.start.tz().cloned();
        let in_zone = |wall: DateTime| match &zone {
            Some(zone) => Moment::Aware(wall, zone.clone()),
            None => Moment::Floating(wall),
        };
        let dateutil_until = rule.until.as_ref().map(|until| match until {
            Moment::Date(_) => Moment::Floating(until.wall()),
            other @ (Moment::Floating(_) | Moment::Aware(..)) => other.clone(),
        });
        let past_until = |wall: DateTime| {
            dateutil_until
                .as_ref()
                .is_some_and(|until| compare(&in_zone(wall), until) == Ordering::Greater)
        };
        let before = |wall: DateTime| compare(&in_zone(wall), to) != Ordering::Greater;
        rrule::expand(&rule.rule, self.start.wall(), &before, &past_until)
            .into_iter()
            .map(in_zone)
            .filter(|start| compare(start, from) != Ordering::Less)
            .filter(|start| {
                rule.until
                    .as_ref()
                    .is_none_or(|until| !is_later(start, until))
            })
            .collect()
    }

    pub(super) fn original_type(&self, moment: Moment) -> Moment {
        if self.original_dates {
            Moment::Date(moment.wall().date())
        } else {
            moment
        }
    }

    pub(super) fn excludes_id(&self, ids: &[DateTime]) -> bool {
        ids.iter().any(|id| self.excluded_ids.contains(id))
    }

    pub(super) fn excludes(&self, start: &Moment, ids: &[DateTime]) -> bool {
        self.excluded_dates.contains(&start.wall().date()) || self.excludes_id(ids)
    }

    pub(super) fn replaced_length(&self, ids: &[DateTime]) -> Option<TimeDelta> {
        ids.iter().fold(None, |found, id| {
            self.replaced_lengths.get(id).copied().or(found)
        })
    }
}

fn exclusions(exdates: &[Moment], zone: Option<&Tz>) -> (HashSet<Date>, HashSet<DateTime>) {
    let mut dates = HashSet::new();
    let mut ids = HashSet::new();
    for exdate in exdates {
        ids.extend(recurrence_ids(exdate));
        if let Moment::Date(day) = exdate {
            dates.insert(*day);
        }
    }
    for exdate in exdates {
        if let Moment::Floating(wall) = to_datetime(exdate, zone) {
            ids.insert(wall);
        }
    }
    (dates, ids)
}
