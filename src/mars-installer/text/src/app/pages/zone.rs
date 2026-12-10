use jiff::Timestamp;
use mars_install_proto::Answer;
use mars_install_proto::Request;

use crate::app::flow::Flow;
use crate::app::pending::Pending;
use crate::app::pick::PickWords;
use crate::app::pick::SHOWN;
use crate::app::pick::Shown;
use crate::catalog::Catalog;
use crate::catalog::Zone;
use crate::draw::Hint;
use crate::draw::Page;
use crate::input::Key;
use crate::words::common;
use crate::words::keys;
use crate::words::zone;

const OFFSET_QUERY: &str = "utc";

struct ZoneQuery<'query> {
    first: [Option<&'query str>; 2],
    chosen: &'query str,
    query: &'query str,
    now: Timestamp,
}

fn squeezed(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|letter| !letter.is_whitespace())
        .map(|letter| if letter == '−' { '-' } else { letter })
        .collect()
}

fn matches(entry: &Zone, query: &str, now: Timestamp) -> bool {
    entry.place.city.to_lowercase().contains(query)
        || entry.place.country.to_lowercase().contains(query)
        || entry.place.id.to_lowercase().contains(query)
        || (query.starts_with(OFFSET_QUERY)
            && squeezed(&entry.offset_at(now)).starts_with(&squeezed(query)))
}

fn shown<'catalog>(catalog: &'catalog Catalog, asked: &ZoneQuery<'_>) -> Vec<&'catalog Zone> {
    if !asked.query.is_empty() {
        return catalog
            .zones
            .iter()
            .filter(|entry| matches(entry, asked.query, asked.now))
            .take(SHOWN)
            .collect();
    }
    let mut picks: Vec<&Zone> = Vec::new();
    let first: Vec<&Zone> = asked
        .first
        .iter()
        .flatten()
        .filter_map(|id| catalog.zone(id))
        .collect();
    for entry in first.iter().copied() {
        if !picks.iter().any(|pick| pick.place.id == entry.place.id) {
            picks.push(entry);
        }
    }
    if let Some(anchor) = first.first() {
        let offset = anchor.offset_at(asked.now);
        let same_country = |entry: &Zone| {
            !anchor.place.country.is_empty() && entry.place.country == anchor.place.country
        };
        let same_offset = |entry: &Zone| entry.offset_at(asked.now) == offset;
        for belongs in [&same_country as &dyn Fn(&Zone) -> bool, &same_offset] {
            for entry in &catalog.zones {
                if picks.len() >= SHOWN {
                    break;
                }
                if belongs(entry) && !picks.iter().any(|pick| pick.place.id == entry.place.id) {
                    picks.push(entry);
                }
            }
        }
    }
    if let Some(entry) = catalog.zone(asked.chosen) {
        if !picks.iter().any(|pick| pick.place.id == entry.place.id) {
            picks.truncate(SHOWN - 1);
            picks.push(entry);
        }
    }
    picks
}

impl Flow {
    fn zone_query<'query>(&'query self, query: &'query str) -> ZoneQuery<'query> {
        ZoneQuery {
            first: [
                self.catalog.live_zone.as_deref(),
                Some(self.language().zone),
            ],
            chosen: &self.zone.chosen,
            query,
            now: self.wall,
        }
    }

    pub(in crate::app) fn zone_key(&mut self, key: &Key) {
        let catalog = &self.catalog;
        let live_zone = catalog.live_zone.clone();
        let language_zone = self.language().zone;
        let chosen = self.zone.chosen.clone();
        let now = self.wall;
        self.zone.press(key, |query| {
            let asked = ZoneQuery {
                first: [live_zone.as_deref(), Some(language_zone)],
                chosen: &chosen,
                query,
                now,
            };
            shown(catalog, &asked)
                .into_iter()
                .map(|entry| entry.place.id.clone())
                .collect()
        });
        self.problem = None;
    }

    pub(in crate::app) fn zone_proceed(&mut self) {
        if self.catalog.zone(&self.zone.chosen).is_none() {
            return;
        }
        let answer = Answer::Timezone {
            zone: self.zone.chosen.clone(),
        };
        self.send(Request::Answer { answer }, Pending::Timezone);
    }

    #[must_use]
    pub(in crate::app) fn zone_page(&self) -> Page {
        let query = self.zone.query();
        let now = self.wall;
        let entries: Vec<Shown> = shown(&self.catalog, &self.zone_query(&query))
            .into_iter()
            .map(|entry| Shown {
                id: entry.place.id.clone(),
                title: entry.place_name(),
                caption: zone::caption(&entry.time_at(now), &entry.offset_at(now)),
            })
            .collect();
        let words = PickWords {
            placeholder: zone::SEARCH,
            noun: zone::NOUN,
        };
        let here = self.catalog.zone(&self.zone.chosen);
        let line = here.map_or_else(String::new, |here| {
            zone::line(&here.time_at(now), &here.day_at(now), &here.place.city)
        });
        Page {
            title: zone::TITLE.to_owned(),
            line,
            rows: self.zone.rows(&entries, self.catalog.zones.len(), &words),
            hints: vec![Hint::new(keys::ARROWS, keys::PICK)],
            next: Some(Hint::new(keys::ENTER, common::NEXT).on_if(here.is_some())),
            ..Page::default()
        }
    }
}
