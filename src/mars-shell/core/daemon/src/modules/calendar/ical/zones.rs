use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::Offset;
use jiff::tz::TimeZone;

use super::content::Component;

#[derive(Clone, Debug)]
pub(crate) struct Tz {
    pub name: Arc<str>,
    pub tz: TimeZone,
}

impl PartialEq for Tz {
    fn eq(&self, other: &Tz) -> bool {
        self.name == other.name
    }
}

impl Tz {
    #[must_use]
    pub(crate) fn utc() -> Tz {
        Tz {
            name: "UTC".into(),
            tz: TimeZone::UTC,
        }
    }

    #[must_use]
    pub(crate) fn instant(&self, wall: DateTime) -> Timestamp {
        self.tz
            .to_ambiguous_zoned(wall)
            .compatible()
            .map_or(Timestamp::UNIX_EPOCH, |zoned| zoned.timestamp())
    }

    #[must_use]
    pub(crate) fn wall(&self, instant: Timestamp) -> DateTime {
        instant.to_zoned(self.tz.clone()).datetime()
    }

    #[must_use]
    pub(crate) fn is_utc(&self) -> bool {
        ["utc", "etc/utc", "z"]
            .iter()
            .any(|name| self.name.eq_ignore_ascii_case(name))
    }
}

pub(crate) struct Zones {
    fixed: HashMap<String, Offset>,
    known: RefCell<HashMap<String, Option<Tz>>>,
}

impl Zones {
    #[must_use]
    pub(crate) fn of(calendar: &Component) -> Zones {
        let mut fixed = HashMap::new();
        let mut vtimezones = Vec::new();
        calendar.walk("VTIMEZONE", &mut vtimezones);
        for vtimezone in vtimezones {
            let Some(id) = vtimezone.get("TZID") else {
                continue;
            };
            let standard = vtimezone
                .subs
                .iter()
                .find(|sub| sub.name == "STANDARD")
                .or(vtimezone.subs.first());
            if let Some(offset) = standard
                .and_then(|sub| sub.get("TZOFFSETTO"))
                .and_then(|prop| offset(&prop.value))
            {
                fixed.insert(id.value.clone(), offset);
            }
        }
        Zones {
            fixed,
            known: RefCell::default(),
        }
    }

    #[must_use]
    pub(super) fn get(&self, tzid: &str) -> Option<Tz> {
        if let Some(found) = self.known.borrow().get(tzid) {
            return found.clone();
        }
        let found = zone(tzid).or_else(|| {
            self.fixed.get(tzid).map(|offset| Tz {
                name: tzid.into(),
                tz: TimeZone::fixed(*offset),
            })
        });
        self.known
            .borrow_mut()
            .insert(tzid.to_string(), found.clone());
        found
    }
}

#[must_use]
pub(crate) fn zone_exact(name: &str) -> Option<Tz> {
    TimeZone::get(name).ok().map(|tz| Tz {
        name: name.into(),
        tz,
    })
}

#[must_use]
fn zone(tzid: &str) -> Option<Tz> {
    zone_exact(tzid.trim().trim_start_matches('/'))
}

fn offset(value: &str) -> Option<Offset> {
    let value = value.trim();
    let (sign, rest) = match value.as_bytes().first()? {
        b'+' => (1, &value[1..]),
        b'-' => (-1, &value[1..]),
        _ => (1, value),
    };
    if rest.len() < 4 || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = rest[0..2].parse().ok()?;
    let minutes: i32 = rest[2..4].parse().ok()?;
    let seconds: i32 = if rest.len() >= 6 {
        rest[4..6].parse().ok()?
    } else {
        0
    };
    Offset::from_seconds(sign * (hours * 3600 + minutes * 60 + seconds)).ok()
}
