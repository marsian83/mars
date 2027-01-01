use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::Value;
use serde_json::json;

use super::calendars;
use super::events;
use super::events::CachedCalendar;
use super::events::Event;
use super::paths::cache_dir;
use super::paths::config_path;

pub(super) struct Gathered {
    pub(super) zone: TimeZone,
    pub(super) list: Vec<Value>,
    pub(super) days: BTreeMap<Date, Vec<Event>>,
}

pub(super) fn read_calendars(today: Date, here: TimeZone) -> Gathered {
    let configured =
        calendars::configured(&std::fs::read_to_string(config_path()).unwrap_or_default());
    let dir = cache_dir();
    let cached: Vec<CachedCalendar> = configured
        .iter()
        .map(|calendar| CachedCalendar {
            text: std::fs::read(dir.join(calendars::cache_name(&calendar.url)))
                .ok()
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()),
            color: calendar.color.clone(),
        })
        .collect();
    let list = configured
        .iter()
        .map(|calendar| {
            json!({"id": calendars::cache_name(&calendar.url).trim_end_matches(".ics"),
                   "name": calendar.name, "color": calendar.color, "where": calendar.place()})
        })
        .collect();
    Gathered {
        list,
        days: events::gather(&cached, today, &here),
        zone: here,
    }
}
