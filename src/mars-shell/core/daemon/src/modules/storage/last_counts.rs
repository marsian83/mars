use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::counting::{Count, Kind, Row};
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
    #[serde(default)]
    pub(super) safe: BTreeMap<String, u64>,
    #[serde(default)]
    pub(super) items: BTreeMap<String, usize>,
}

impl Saved {
    #[must_use]
    pub(super) fn safe_bytes(&self, row: Row) -> u64 {
        self.safe.get(row.id()).copied().unwrap_or_default()
    }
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

#[must_use]
pub(super) fn big_growth(total: u64) -> u64 {
    (total / BIG_PART_OF_THE_DISK).clamp(SMALLEST_GROWTH, ALWAYS_BIG_GROWTH)
}

fn last_much_smaller(before: &[Saved], used: u64, total: u64) -> Option<&Saved> {
    let big = big_growth(total);
    let mut before = before.iter();
    before.find(|then| used.saturating_sub(then.used) >= big)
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
            safe: count
                .rows
                .iter()
                .filter(|row| Row::named(&row.id).is_some_and(|row| row.kind() == Kind::Safe))
                .map(|row| (row.id.clone(), row.safe_bytes))
                .collect(),
            items: count
                .rows
                .iter()
                .filter(|row| row.items > 0)
                .map(|row| (row.id.clone(), row.items))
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
    pub(super) fn growth_until_now(&self, used: u64, total: u64) -> Option<Growth> {
        let then = last_much_smaller(&self.newest_first, used, total)?;
        Some(Growth {
            bytes: used - then.used,
            since: then.at,
            rows: Vec::new(),
        })
    }

    #[must_use]
    pub(super) fn growth_until(&self, now: &Saved, total: u64) -> Option<Growth> {
        let then = last_much_smaller(&self.newest_first, now.used, total)?;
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

    fn counted_later(before: &LastCounts, videos: u64, at: i64) -> (LastCounts, Option<Growth>) {
        let after = before.with(&count(videos), at);
        let growth = before.growth_until(&after.newest_first[0], 1000 * GB);
        (after, growth)
    }

    #[test]
    fn the_first_count_grew_by_nothing_and_growth_names_the_shortest_time() {
        let (first, growth) = counted_later(&LastCounts::default(), 10, 0);
        assert_eq!(growth, None);
        let (a_little, growth) = counted_later(&first, 12, 2 * DAY);
        assert_eq!(growth, None);
        let on_a_small_disk = first.growth_until(&a_little.newest_first[0], 100 * GB);
        assert_eq!(on_a_small_disk.unwrap().since, 0);
        let (_, growth) = counted_later(&a_little, 20, 2 * DAY + HOUR / 2);
        let growth = growth.unwrap();
        assert_eq!((growth.bytes, growth.since), (8 * GB, 2 * DAY));
        assert_eq!(growth.rows, [("videos".to_string(), 8 * GB)]);
    }

    #[test]
    fn a_count_compares_with_the_same_one_the_page_opened_with() {
        let (older, _) = counted_later(&LastCounts::default(), 18, 0);
        let (newer, _) = counted_later(&older, 10, 3 * HOUR);
        let opened = newer.growth_until_now(120 * GB, 1000 * GB).unwrap();
        let (kept, growth) = counted_later(&newer, 20, 6 * HOUR);
        let growth = growth.unwrap();
        assert_eq!((opened.bytes, opened.since), (10 * GB, 3 * HOUR));
        assert_eq!((growth.bytes, growth.since), (opened.bytes, opened.since));
        assert_eq!(growth.rows, [("videos".to_string(), 10 * GB)]);
        assert!(kept.newest_first.iter().all(|saved| saved.at != 3 * HOUR));
    }

    #[test]
    fn builds_that_became_old_are_no_growth() {
        let saved = |at: i64, used: u64, rows: [(Row, u64); 3]| Saved {
            at,
            used: used * GB,
            rows: rows
                .map(|(row, size)| (row.id().to_string(), size * GB))
                .into(),
            ..Saved::default()
        };
        let now = saved(
            DAY,
            106,
            [(Row::Projects, 10), (Row::OldBuilds, 42), (Row::Videos, 6)],
        );
        let before = LastCounts {
            newest_first: vec![saved(
                0,
                100,
                [(Row::Projects, 50), (Row::OldBuilds, 0), (Row::Videos, 2)],
            )],
        };
        let rows = before.growth_until(&now, 500 * GB).unwrap().rows;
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
