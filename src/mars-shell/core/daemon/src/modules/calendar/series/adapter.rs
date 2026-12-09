use std::cmp::Ordering;

use jiff::civil::DateTime;

use super::super::ical;
use super::super::ical::Component;
use super::super::ical::Length;
use super::super::ical::Moment;
use super::super::ical::TimeDelta;
use super::super::ical::Tz;
use super::super::ical::Zones;
use super::moment_math::comparable;
use super::moment_math::compare;
use super::moment_math::difference;
use super::moment_math::recurrence_ids;
use super::moment_math::shifted;
use super::moment_math::to_datetime;

const UNSEQUENCED: i64 = -1;

pub(crate) struct TimeReader {
    pub zones: Zones,
    pub wr_timezone: Option<Tz>,
}

impl TimeReader {
    fn moment(&self, prop: &ical::Prop) -> Option<Moment> {
        ical::date_value(prop, &self.zones).map(|moment| self.in_wr_timezone(moment))
    }

    fn in_wr_timezone(&self, moment: Moment) -> Moment {
        let Some(wr_timezone) = &self.wr_timezone else {
            return moment;
        };
        match moment {
            Moment::Aware(wall, zone) if zone.is_utc() => {
                Moment::Aware(wr_timezone.wall(zone.instant(wall)), wr_timezone.clone())
            }
            Moment::Floating(wall) => Moment::Aware(wall, wr_timezone.clone()),
            other @ (Moment::Date(_) | Moment::Aware(..)) => other,
        }
    }

    pub(super) fn moments(
        &self,
        component: &Component,
        name: &str,
    ) -> Vec<(Moment, Option<Length>)> {
        component
            .all(name)
            .flat_map(|prop| ical::date_values(prop, &self.zones))
            .map(|(moment, length)| {
                let length = length.map(|length| match length {
                    Length::Until(until) => Length::Until(self.in_wr_timezone(until)),
                    span @ Length::Span(_) => span,
                });
                (self.in_wr_timezone(moment), length)
            })
            .collect()
    }
}

pub(crate) struct EventAdapter<'calendar> {
    pub component: &'calendar Component,
    pub uid: String,
    pub(super) start: Moment,
    pub(super) end: Moment,
    pub(super) recurrence_id: Option<Moment>,
    pub(super) recurrence_ids: Vec<DateTime>,
    pub(super) this_and_future: bool,
    pub(super) sequence: i64,
}

#[derive(Clone, Copy, Default)]
pub(super) struct QueryWidening {
    pub(super) before: TimeDelta,
    pub(super) after: TimeDelta,
}

impl<'calendar> EventAdapter<'calendar> {
    pub(crate) fn new(
        component: &'calendar Component,
        reader: &TimeReader,
        position: usize,
    ) -> Option<EventAdapter<'calendar>> {
        let raw_start = reader.moment(component.get("DTSTART")?)?;
        let raw_end = raw_end(component, reader, &raw_start);
        let mut span = comparable(&[&raw_start, &raw_end]);
        if compare(&span[0], &span[1]) == Ordering::Greater {
            span.swap(0, 1);
        }
        let [start, end]: [Moment; 2] = span
            .try_into()
            .expect("comparable gives back one moment for each it was given");
        let recurrence_id_prop = component.get("RECURRENCE-ID");
        let recurrence_id = recurrence_id_prop.and_then(|prop| reader.moment(prop));
        Some(EventAdapter {
            component,
            uid: component
                .get("UID")
                .map_or_else(|| format!("#{position}"), |prop| prop.value.clone()),
            start,
            end,
            recurrence_ids: recurrence_id
                .as_ref()
                .map(recurrence_ids)
                .unwrap_or_default(),
            this_and_future: recurrence_id_prop.and_then(|prop| prop.param("RANGE"))
                == Some("THISANDFUTURE"),
            recurrence_id,
            sequence: component
                .get("SEQUENCE")
                .and_then(|prop| prop.value.trim().parse().ok())
                .unwrap_or(UNSEQUENCED),
        })
    }

    pub(super) fn is_modification(&self) -> bool {
        !self.recurrence_ids.is_empty()
    }

    pub(super) fn duration(&self) -> TimeDelta {
        difference(&self.end, &self.start)
    }

    pub(super) fn has_recurrence_rules(&self) -> bool {
        self.component.has("RRULE") || self.component.has("RDATE") || self.component.has("EXDATE")
    }

    pub(super) fn extend_query_span_by(&self) -> QueryWidening {
        let mut widening = QueryWidening {
            before: self.duration(),
            after: TimeDelta::default(),
        };
        if let Some(recurrence_id) = &self.recurrence_id {
            let all = comparable(&[&self.start, &self.end, recurrence_id]);
            match compare(&all[0], &all[2]) {
                Ordering::Less => widening.after = difference(&all[2], &all[0]),
                Ordering::Greater => widening.before = difference(&all[1], &all[2]),
                Ordering::Equal => {}
            }
        }
        widening
    }

    pub(super) fn move_recurrences_by(&self) -> TimeDelta {
        match (&self.recurrence_id, self.this_and_future) {
            (Some(recurrence_id), true) => {
                let both = comparable(&[&self.start, recurrence_id]);
                difference(&both[0], &both[1])
            }
            _ => TimeDelta::default(),
        }
    }

    pub(super) fn occurrence(&self) -> Occurrence<'calendar> {
        Occurrence {
            component: self.component,
            start: self.start.clone(),
            end: self.end.clone(),
        }
    }
}

fn raw_end(component: &Component, reader: &TimeReader, raw_start: &Moment) -> Moment {
    if let Some(end) = component.get("DTEND").and_then(|prop| reader.moment(prop)) {
        return end;
    }
    match component
        .get("DURATION")
        .and_then(|prop| ical::duration(&prop.value))
    {
        Some(length) if length.seconds_part() != 0 && raw_start.is_date() => {
            shifted(&to_datetime(raw_start, None), length)
        }
        Some(length) => shifted(raw_start, length),
        None if raw_start.is_date() => shifted(raw_start, TimeDelta::DAY),
        None => raw_start.clone(),
    }
}

pub(crate) struct Occurrence<'calendar> {
    pub component: &'calendar Component,
    pub start: Moment,
    pub end: Moment,
}
