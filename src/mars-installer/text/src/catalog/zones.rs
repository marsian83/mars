use std::collections::HashMap;

use jiff::Timestamp;
use jiff::tz;
use jiff::tz::TimeZone;
use mars_install_proto::CatalogZone;

use crate::format;

const UTC: &str = "UTC";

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
pub(crate) fn countries_of(countries_tab: &str) -> HashMap<String, String> {
    rows_of(countries_tab)
        .filter_map(|columns| {
            Some((
                (*columns.first()?).to_owned(),
                (*columns.get(1)?).to_owned(),
            ))
        })
        .collect()
}

#[must_use]
pub(crate) fn zones_of(
    entries: Vec<CatalogZone>,
    countries: &HashMap<String, String>,
) -> Vec<Zone> {
    entries
        .into_iter()
        .filter_map(|entry| {
            let tz = tz::db().get(&entry.id).ok()?;
            let place = Place {
                city: entry
                    .id
                    .rsplit('/')
                    .next()
                    .unwrap_or(&entry.id)
                    .replace('_', " "),
                country: countries
                    .get(&entry.country_code)
                    .cloned()
                    .unwrap_or_default(),
                id: entry.id,
            };
            Some(Zone { place, tz })
        })
        .collect()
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
    fn zones_name_their_city_and_country() {
        let countries = countries_of("# codes\nAR\tArgentina\nDE\tGermany\n");
        let entries = vec![CatalogZone {
            id: "America/Argentina/Buenos_Aires".to_owned(),
            country_code: "AR".to_owned(),
        }];
        let zones = zones_of(entries, &countries);
        assert_eq!(zones[0].place.city, "Buenos Aires");
        assert_eq!(zones[0].place.country, "Argentina");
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
