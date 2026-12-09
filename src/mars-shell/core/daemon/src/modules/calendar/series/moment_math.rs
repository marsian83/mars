use std::cmp::Ordering;

use jiff::Timestamp;
use jiff::civil::DateTime;

use super::super::ical;
use super::super::ical::Moment;
use super::super::ical::TimeDelta;
use super::super::ical::Tz;

fn instant_of(moment: &Moment) -> Option<Timestamp> {
    match moment {
        Moment::Aware(wall, zone) => Some(zone.instant(*wall)),
        Moment::Date(_) | Moment::Floating(_) => None,
    }
}

pub(super) fn compare(a: &Moment, b: &Moment) -> Ordering {
    match (a, b) {
        (Moment::Aware(wall_a, zone_a), Moment::Aware(wall_b, zone_b)) if zone_a == zone_b => {
            wall_a.cmp(wall_b)
        }
        (Moment::Aware(..), Moment::Aware(..)) => instant_of(a).cmp(&instant_of(b)),
        (Moment::Date(day_a), Moment::Date(day_b)) => day_a.cmp(day_b),
        _ => a.wall().cmp(&b.wall()),
    }
}

pub(super) fn to_datetime(moment: &Moment, zone: Option<&Tz>) -> Moment {
    let wall = moment.wall();
    match (moment, zone) {
        (Moment::Aware(..), Some(_)) => moment.clone(),
        (Moment::Aware(wall, _), None) => Moment::Floating(*wall),
        (_, Some(zone)) => Moment::Aware(wall, zone.clone()),
        (_, None) => Moment::Floating(wall),
    }
}

pub(super) fn comparable(moments: &[&Moment]) -> Vec<Moment> {
    if moments.iter().all(|moment| moment.is_date()) {
        return moments.iter().map(|moment| (*moment).clone()).collect();
    }
    let zone = moments.iter().find_map(|moment| moment.tz()).cloned();
    moments
        .iter()
        .map(|moment| to_datetime(moment, zone.as_ref()))
        .collect()
}

pub(super) fn is_later(a: &Moment, b: &Moment) -> bool {
    let both = comparable(&[a, b]);
    compare(&both[0], &both[1]) == Ordering::Greater
}

pub(super) fn difference(end: &Moment, start: &Moment) -> TimeDelta {
    let seconds = match (end, start) {
        (Moment::Aware(end_wall, end_zone), Moment::Aware(start_wall, start_zone))
            if end_zone != start_zone =>
        {
            end_zone.instant(*end_wall).as_second() - start_zone.instant(*start_wall).as_second()
        }
        _ => end.wall().duration_since(start.wall()).as_secs(),
    };
    TimeDelta { seconds }
}

pub(super) fn shifted(moment: &Moment, by: TimeDelta) -> Moment {
    let on_wall = |wall: &DateTime| {
        wall.checked_add(jiff::SignedDuration::from_secs(by.seconds))
            .unwrap_or(*wall)
    };
    match moment {
        Moment::Date(day) => Moment::Date(
            day.checked_add(jiff::Span::new().days(by.days()))
                .unwrap_or(*day),
        ),
        Moment::Floating(wall) => Moment::Floating(on_wall(wall)),
        Moment::Aware(wall, zone) => Moment::Aware(on_wall(wall), zone.clone()),
    }
}

pub(super) fn shifted_back(moment: &Moment, by: TimeDelta) -> Moment {
    let back = match moment {
        Moment::Date(_) => TimeDelta {
            seconds: -by.days() * ical::SECONDS_PER_DAY,
        },
        Moment::Floating(_) | Moment::Aware(..) => TimeDelta {
            seconds: -by.seconds,
        },
    };
    shifted(moment, back)
}

pub(super) fn recurrence_ids(moment: &Moment) -> Vec<DateTime> {
    match moment {
        Moment::Date(_) | Moment::Floating(_) => vec![moment.wall()],
        Moment::Aware(wall, zone) => vec![Tz::utc().wall(zone.instant(*wall)), *wall],
    }
}

pub(super) fn span_contains(
    span_start: &Moment,
    span_stop: &Moment,
    start: &Moment,
    stop: &Moment,
) -> bool {
    let all = comparable(&[span_start, span_stop, start, stop]);
    let (span_start, span_stop, start, stop) = (&all[0], &all[1], &all[2], &all[3]);
    if compare(start, stop) == Ordering::Equal {
        if compare(span_start, span_stop) == Ordering::Equal {
            return compare(start, span_start) == Ordering::Equal;
        }
        return compare(span_start, start) != Ordering::Greater
            && compare(start, span_stop) == Ordering::Less;
    }
    if compare(span_start, span_stop) == Ordering::Equal {
        return compare(start, span_start) != Ordering::Greater
            && compare(span_start, stop) == Ordering::Less;
    }
    compare(start, span_stop) == Ordering::Less && compare(span_start, stop) == Ordering::Less
}
