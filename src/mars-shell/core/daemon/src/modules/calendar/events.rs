use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::OnceLock;

use jiff::Zoned;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use regex::Regex;

use super::ical;
use super::ical::Component;
use super::ical::Moment;
use super::ical::Zones;
use super::series::EventAdapter;
use super::series::Occurrence;
use super::series::Series;
use super::series::TimeReader;
use crate::util::py;

const BACK_MONTHS: i64 = 2;
const AHEAD_DAYS: i64 = 400;
const MOST_DAYS_IN_A_MONTH: i64 = 31;

const MEETING_LINKS: [&str; 3] = [
    r"https://(?:[\w-]+\.)?zoom\.us/(?:j|my|w|s)/[^\s<>\x22'\\]+",
    r"https://meet\.google\.com/[a-z]{3}-[a-z]{4}-[a-z]{3}",
    r"https://teams\.microsoft\.com/l/meetup-join/[^\s<>\x22'\\]+",
];

const MEETING_LINK_FIELDS: [&str; 4] = ["URL", "X-GOOGLE-CONFERENCE", "LOCATION", "DESCRIPTION"];

#[derive(Clone, Debug)]
pub(super) struct Event {
    pub start: Zoned,
    pub end: Zoned,
    pub all_day: bool,
    pub title: String,
    pub color: String,
    pub link: String,
}

impl Event {
    #[must_use]
    pub(super) fn key(&self) -> String {
        format!(
            "{}|{}",
            python_float_seconds(self.start.timestamp()),
            self.title
        )
    }

    fn last_day(&self) -> Date {
        if self.end <= self.start {
            return self.start.date();
        }
        self.end
            .datetime()
            .checked_sub(jiff::SignedDuration::from_micros(1))
            .map_or(self.end.date(), jiff::civil::DateTime::date)
    }
}

fn python_float_seconds(instant: jiff::Timestamp) -> String {
    if instant.subsec_nanosecond() == 0 {
        format!("{}.0", instant.as_second())
    } else {
        format!("{}", instant.as_microsecond() as f64 / 1e6)
    }
}

fn meeting_pattern() -> &'static Regex {
    static MEETING: OnceLock<Regex> = OnceLock::new();
    MEETING.get_or_init(|| {
        Regex::new(&MEETING_LINKS.join("|")).expect("the meeting link patterns are valid regexes")
    })
}

fn meeting_link(component: &Component) -> String {
    for field in MEETING_LINK_FIELDS {
        let Some(prop) = component.get(field) else {
            continue;
        };
        let value = if field == "URL" {
            prop.value.clone()
        } else {
            ical::text(&prop.value)
        };
        if let Some(found) = meeting_pattern().find(&value) {
            return found
                .as_str()
                .trim_end_matches(['.', ',', ')', ';'])
                .to_string();
        }
    }
    String::new()
}

fn declined_by(component: &Component, me: &str) -> bool {
    component.all("ATTENDEE").any(|attendee| {
        attendee.value.to_lowercase() == me
            && attendee.param("PARTSTAT").unwrap_or("").to_uppercase() == "DECLINED"
    })
}

fn text_of(component: &Component, name: &str) -> String {
    component
        .get(name)
        .map(|prop| ical::text(&prop.value))
        .unwrap_or_default()
}

fn local(moment: &Moment, here: &TimeZone) -> Zoned {
    match moment {
        Moment::Aware(wall, zone) => zone.instant(*wall).to_zoned(here.clone()),
        Moment::Date(_) | Moment::Floating(_) => here
            .to_ambiguous_zoned(moment.wall())
            .compatible()
            .unwrap_or_else(|_| jiff::Timestamp::UNIX_EPOCH.to_zoned(here.clone())),
    }
}

fn time_reader(calendar: &Component) -> TimeReader {
    let named = calendar
        .get("X-WR-TIMEZONE")
        .map(|prop| ical::text(&prop.value));
    let wr_timezone = named.and_then(|name| {
        let zone = ical::zone_exact(&name);
        if zone.is_none() {
            log::info!(
                "calendar: no time zone {name:?}, so its times are read as they are written"
            );
        }
        zone
    });
    TimeReader {
        zones: Zones::of(calendar),
        wr_timezone,
    }
}

fn adapters_by_uid<'calendar>(
    calendar: &'calendar Component,
    reader: &TimeReader,
) -> Vec<Vec<EventAdapter<'calendar>>> {
    let mut vevents = Vec::new();
    calendar.walk("VEVENT", &mut vevents);
    let mut by_uid: Vec<Vec<EventAdapter>> = Vec::new();
    let mut position_of_uid: HashMap<String, usize> = HashMap::new();
    for (position, vevent) in vevents.into_iter().enumerate() {
        let Some(adapter) = EventAdapter::new(vevent, reader, position) else {
            log::info!("calendar: an event without a start, left out");
            continue;
        };
        if let Some(&index) = position_of_uid.get(&adapter.uid) {
            by_uid[index].push(adapter);
        } else {
            position_of_uid.insert(adapter.uid.clone(), by_uid.len());
            by_uid.push(vec![adapter]);
        }
    }
    by_uid
}

struct Owner {
    color: String,
    me: String,
}

impl Owner {
    fn event_of(&self, occurrence: &Occurrence, here: &TimeZone) -> Option<Event> {
        let status = text_of(occurrence.component, "STATUS");
        if status.to_uppercase() == "CANCELLED" || declined_by(occurrence.component, &self.me) {
            return None;
        }
        let summary = text_of(occurrence.component, "SUMMARY");
        let title = py::strip(&summary);
        Some(Event {
            start: local(&occurrence.start, here),
            end: local(&occurrence.end, here),
            all_day: occurrence.start.is_date(),
            title: if title.is_empty() {
                "Untitled".into()
            } else {
                title.to_string()
            },
            color: self.color.clone(),
            link: meeting_link(occurrence.component),
        })
    }
}

fn expand(text: &str, color: &str, from: Date, to: Date, here: &TimeZone) -> Option<Vec<Event>> {
    let calendar = ical::parse(text)?;
    let reader = time_reader(&calendar);
    let owner = Owner {
        color: color.to_string(),
        me: format!(
            "mailto:{}",
            text_of(&calendar, "X-WR-CALNAME").to_lowercase()
        ),
    };
    let (from, to) = (Moment::Date(from), Moment::Date(to));
    let mut events = Vec::new();
    for adapters in adapters_by_uid(&calendar, &reader) {
        let series = Series::new(&adapters, &reader);
        events.extend(
            series
                .between(&from, &to)
                .iter()
                .filter_map(|occurrence| owner.event_of(occurrence, here)),
        );
    }
    Some(events)
}

#[must_use]
fn window(today: Date) -> (Date, Date) {
    let first = today.first_of_month();
    let back = first
        .checked_sub(jiff::Span::new().days(MOST_DAYS_IN_A_MONTH * BACK_MONTHS))
        .unwrap_or(first)
        .first_of_month();
    (
        back,
        today
            .checked_add(jiff::Span::new().days(AHEAD_DAYS))
            .unwrap_or(today),
    )
}

pub(super) struct CachedCalendar {
    pub text: Option<String>,
    pub color: String,
}

#[must_use]
pub(super) fn gather(
    calendars: &[CachedCalendar],
    today: Date,
    here: &TimeZone,
) -> BTreeMap<Date, Vec<Event>> {
    let (from, to) = window(today);
    let mut days: BTreeMap<Date, Vec<Event>> = BTreeMap::new();
    for calendar in calendars {
        let Some(text) = &calendar.text else {
            continue;
        };
        let Some(events) = expand(text, &calendar.color, from, to, here) else {
            log::info!("calendar: one of the links gave something that isn't a calendar");
            continue;
        };
        for event in events {
            let last = event.last_day();
            let mut day = event.start.date();
            while day <= last {
                days.entry(day).or_default().push(event.clone());
                let Ok(next) = day.tomorrow() else {
                    break;
                };
                day = next;
            }
        }
    }
    for events in days.values_mut() {
        events.sort_by(|a, b| {
            (!a.all_day, a.start.timestamp(), &a.title).cmp(&(
                !b.all_day,
                b.start.timestamp(),
                &b.title,
            ))
        });
    }
    days
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calendar(start: &str, rule: &str) -> CachedCalendar {
        CachedCalendar {
            text: Some(format!(
                "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:one\nDTSTART:{start}\n{rule}\
                 SUMMARY:One\nEND:VEVENT\nEND:VCALENDAR\n"
            )),
            color: "accent".to_string(),
        }
    }

    #[test]
    fn a_calendar_with_a_value_that_is_not_ascii_leaves_the_others_readable() {
        let calendars = [
            calendar("€€12", ""),
            calendar("20261116T€€", ""),
            calendar("20261116T090000", "RRULE:FREQ=WEEKLY;BYDAY=€\n"),
            calendar("20261116T090000", ""),
        ];
        let today: Date = "2026-11-16".parse().unwrap();
        let days = gather(&calendars, today, &TimeZone::UTC);
        assert_eq!(days.len(), 1);
        assert_eq!(
            days[&today].len(),
            2,
            "the unreadable rule's own day, and the last calendar"
        );
    }

    fn days_of(calendar: CachedCalendar) -> Vec<String> {
        let today: Date = "2026-11-16".parse().unwrap();
        gather(&[calendar], today, &TimeZone::UTC)
            .keys()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn a_rule_that_cannot_be_read_leaves_the_event_on_its_own_day() {
        let weekly = |rest: &str| {
            days_of(calendar(
                "20261116T090000Z",
                &format!("RRULE:FREQ=WEEKLY{rest}\n"),
            ))
        };
        assert_eq!(weekly(";UNTIL=soon"), ["2026-11-16"]);
        assert_eq!(weekly(";BYDAY=XX"), ["2026-11-16"]);
        assert_eq!(weekly(";COUNT=-3;UNTIL=20261123T090000Z").len(), 2);
    }

    #[test]
    fn an_event_without_a_start_costs_only_itself() {
        let text = "BEGIN:VCALENDAR\nVERSION:2.0\nX-WR-TIMEZONE:Not/AZone\nBEGIN:VEVENT\n\
                    UID:none\nSUMMARY:None\nEND:VEVENT\nBEGIN:VEVENT\nUID:one\n\
                    DTSTART:20261116T090000Z\nSUMMARY:One\nEND:VEVENT\nEND:VCALENDAR\n";
        let calendar = CachedCalendar {
            text: Some(text.to_string()),
            color: "accent".to_string(),
        };
        assert_eq!(days_of(calendar), ["2026-11-16"]);
    }
}
