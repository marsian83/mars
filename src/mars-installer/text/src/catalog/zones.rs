use std::collections::HashMap;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::format;

const UTC: &str = "UTC";
const ZONE_COLUMNS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) id: String,
    pub(crate) city: String,
    pub(crate) country: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Zone {
    pub(crate) place: Place,
    pub(crate) tz: TimeZone,
}

impl Zone {
    #[must_use]
    pub(crate) fn offset_at(&self, now: Timestamp) -> String {
        format::offset_text(self.tz.to_offset(now).seconds())
    }

    #[must_use]
    pub(crate) fn time_at(&self, now: Timestamp) -> String {
        now.to_zoned(self.tz.clone()).strftime("%H:%M").to_string()
    }

    #[must_use]
    pub(crate) fn day_at(&self, now: Timestamp) -> String {
        now.to_zoned(self.tz.clone())
            .strftime("%A %-d %B")
            .to_string()
    }

    #[must_use]
    pub(crate) fn place_name(&self) -> String {
        if self.place.country.is_empty() {
            self.place.city.clone()
        } else {
            format!("{}, {}", self.place.city, self.place.country)
        }
    }
}

#[must_use]
pub(crate) fn places_of(zone_tab: &str, countries_tab: &str) -> Vec<Place> {
    let countries: HashMap<&str, &str> = rows_of(countries_tab)
        .filter_map(|columns| Some((*columns.first()?, *columns.get(1)?)))
        .collect();
    let mut places: Vec<Place> = rows_of(zone_tab)
        .filter(|columns| columns.len() >= ZONE_COLUMNS)
        .map(|columns| {
            let id = columns[2];
            let country = columns[0]
                .split(',')
                .next()
                .and_then(|code| countries.get(code))
                .copied()
                .unwrap_or_default();
            Place {
                id: id.to_owned(),
                city: id.rsplit('/').next().unwrap_or(id).replace('_', " "),
                country: country.to_owned(),
            }
        })
        .collect();
    places.sort_by(|left, right| left.id.cmp(&right.id));
    places.push(Place {
        id: UTC.to_owned(),
        city: UTC.to_owned(),
        country: String::new(),
    });
    places
}

fn rows_of(table: &str) -> impl Iterator<Item = Vec<&str>> {
    table
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| line.split('\t').collect())
}

#[must_use]
pub(crate) fn zone_named(link_target: &str) -> Option<String> {
    let (_, zone) = link_target.split_once("zoneinfo/")?;
    (zone != UTC && !zone.is_empty()).then(|| zone.to_owned())
}

#[cfg(test)]
mod tests {
    use jiff::tz::Offset;

    use super::*;

    #[test]
    fn places_name_their_city_and_country_and_end_with_utc() {
        let zone_tab = "# comment\nDE\t+5230+01322\tEurope/Berlin\nAR\t-3436-05827\tAmerica/Argentina/Buenos_Aires\n";
        let countries = "# codes\nAR\tArgentina\nDE\tGermany\n";
        let places = places_of(zone_tab, countries);
        assert_eq!(places[0].city, "Buenos Aires");
        assert_eq!(places[0].country, "Argentina");
        assert_eq!(places[1].id, "Europe/Berlin");
        assert_eq!(places[2].id, "UTC");
    }

    #[test]
    fn the_live_zone_comes_from_the_localtime_link_unless_it_is_utc() {
        assert_eq!(
            zone_named("/usr/share/zoneinfo/Europe/Berlin").as_deref(),
            Some("Europe/Berlin")
        );
        assert_eq!(zone_named("../usr/share/zoneinfo/UTC"), None);
    }

    #[test]
    fn a_zone_tells_its_time_day_and_offset() {
        let zone = Zone {
            place: Place {
                id: "Europe/Berlin".to_owned(),
                city: "Berlin".to_owned(),
                country: "Germany".to_owned(),
            },
            tz: TimeZone::fixed(Offset::constant(1)),
        };
        let now: Timestamp = "2026-12-08T13:05:00Z".parse().unwrap();
        assert_eq!(zone.time_at(now), "14:05");
        assert_eq!(zone.day_at(now), "Tuesday 8 December");
        assert_eq!(zone.offset_at(now), "UTC+1");
        assert_eq!(zone.place_name(), "Berlin, Germany");
    }
}
