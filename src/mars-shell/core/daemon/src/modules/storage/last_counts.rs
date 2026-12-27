use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::counting::{Count, Row};
use super::private_file;
use crate::util::xdg;

const FILE: &str = "mars/storage-count.json";
const HOUR: i64 = 60 * 60;
const DAY: i64 = 24 * HOUR;
const AGES: [i64; 5] = [HOUR, DAY, 7 * DAY, 30 * DAY, 90 * DAY];
const SMALLEST_GROWTH: u64 = 1_000_000_000;
const ALWAYS_BIG_GROWTH: u64 = 5_000_000_000;
const BIG_PART_OF_THE_DISK: u64 = 50;
const MOST_ROWS_NAMED: usize = 2;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Saved {
    pub(super) at: i64,
    pub(super) used: u64,
    pub(super) rows: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct LastCounts {
    newest_first: Vec<Saved>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Growth {
    pub(super) bytes: u64,
    pub(super) since: i64,
    pub(super) rows: Vec<(String, u64)>,
}

fn file() -> PathBuf {
    xdg::state().join(FILE)
}

fn with_builds_in_projects(rows: &BTreeMap<String, u64>) -> BTreeMap<String, u64> {
    let mut rows = rows.clone();
    if let Some(builds) = rows.remove(Row::OldBuilds.id()) {
        *rows.entry(Row::Projects.id().to_string()).or_default() += builds;
    }
    rows
}

impl LastCounts {
    #[must_use]
    pub(super) fn read() -> LastCounts {
        private_file::load(&file())
    }

    pub(super) fn save(&self) -> io::Result<()> {
        private_file::save(&file(), self)
    }

    #[must_use]
    pub(super) fn newest(&self) -> Option<&Saved> {
        self.newest_first.first()
    }

    #[must_use]
    pub(super) fn with(&self, count: &Count, now: i64) -> LastCounts {
        let newest = Saved {
            at: now,
            used: count.space.used,
            rows: count
                .rows
                .iter()
                .map(|row| (row.id.clone(), row.bytes))
                .collect(),
        };
        let mut kept = vec![newest];
        let mut since = 0;
        for until in AGES {
            let of_this_age = self
                .newest_first
                .iter()
                .filter(|saved| (since..until).contains(&(now - saved.at)));
            kept.extend(of_this_age.min_by_key(|saved| saved.at).cloned());
            since = until;
        }
        LastCounts { newest_first: kept }
    }

    #[must_use]
    pub(super) fn growth(&self, total: u64) -> Option<Growth> {
        let (now, before) = self.newest_first.split_first()?;
        let big = (total / BIG_PART_OF_THE_DISK).clamp(SMALLEST_GROWTH, ALWAYS_BIG_GROWTH);
        let then = before
            .iter()
            .find(|then| now.used.saturating_sub(then.used) >= big)?;
        let before_that = with_builds_in_projects(&then.rows);
        let mut rows: Vec<(String, u64)> = with_builds_in_projects(&now.rows)
            .iter()
            .filter(|(id, _)| *id != Row::Rest.id())
            .filter_map(|(id, bytes)| {
                let grown = bytes.saturating_sub(before_that.get(id).copied().unwrap_or_default());
                (grown >= SMALLEST_GROWTH).then(|| (id.clone(), grown))
            })
            .collect();
        rows.sort_by_key(|(_, grown)| Reverse(*grown));
        rows.truncate(MOST_ROWS_NAMED);
        Some(Growth {
            bytes: now.used - then.used,
            since: then.at,
            rows,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::counting::{RowCount, Space};
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn count(videos: u64) -> Count {
        Count {
            space: Space {
                used: (100 + videos) * GB,
                ..Space::default()
            },
            rows: vec![RowCount {
                id: "videos".to_string(),
                bytes: videos * GB,
                ..RowCount::default()
            }],
            ..Count::default()
        }
    }

    #[test]
    fn the_first_count_grew_by_nothing_and_growth_names_the_shortest_time() {
        let first = LastCounts::default().with(&count(10), 0);
        assert_eq!(first.growth(1000 * GB), None);
        let a_little = first.with(&count(12), 2 * DAY);
        assert_eq!(a_little.growth(1000 * GB), None);
        assert_eq!(a_little.growth(100 * GB).unwrap().since, 0);
        let more = a_little.with(&count(20), 2 * DAY + HOUR / 2);
        let growth = more.growth(1000 * GB).unwrap();
        assert_eq!((growth.bytes, growth.since), (8 * GB, 2 * DAY));
        assert_eq!(growth.rows, [("videos".to_string(), 8 * GB)]);
    }

    #[test]
    fn builds_that_became_old_are_no_growth() {
        let saved = |at: i64, used: u64, rows: [(Row, u64); 3]| Saved {
            at,
            used: used * GB,
            rows: rows
                .map(|(row, size)| (row.id().to_string(), size * GB))
                .into(),
        };
        let counts = LastCounts {
            newest_first: vec![
                saved(
                    DAY,
                    106,
                    [(Row::Projects, 10), (Row::OldBuilds, 42), (Row::Videos, 6)],
                ),
                saved(
                    0,
                    100,
                    [(Row::Projects, 50), (Row::OldBuilds, 0), (Row::Videos, 2)],
                ),
            ],
        };
        let rows = counts.growth(500 * GB).unwrap().rows;
        let grown = [(Row::Videos, 4), (Row::Projects, 2)];
        assert_eq!(
            rows,
            grown.map(|(row, size)| (row.id().to_string(), size * GB))
        );
    }

    #[test]
    fn a_year_of_counts_keeps_one_for_each_age() {
        let mut counts = LastCounts::default();
        for hour in 0..24 * 365 {
            counts = counts.with(&count(hour), i64::try_from(hour).unwrap() * HOUR);
            assert!(counts.newest_first.len() <= AGES.len() + 1);
        }
        let ages: Vec<i64> = counts
            .newest_first
            .iter()
            .map(|saved| (counts.newest_first[0].at - saved.at) / DAY)
            .collect();
        assert!(ages.iter().any(|age| (7..30).contains(age)), "{ages:?}");
        assert!(ages.iter().any(|age| (30..90).contains(age)), "{ages:?}");
    }
}
