use std::cmp::Reverse;

use super::counting::{Count, Kind, ROWS, Row, RowCount};
use super::last_counts::Saved;

pub(super) const SMALLEST_SHOWN: u64 = 1_000_000;
const NOT_KNOWN_TO_BE_THERE_YET: [Row; 2] = [Row::OldBuilds, Row::Projects];

#[derive(Debug, Default)]
pub(super) struct RowOrder {
    rows: Vec<Row>,
    is_final: bool,
}

impl RowOrder {
    #[must_use]
    pub(super) fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub(super) fn follow(&mut self, count: &Count, before: Option<&Saved>) {
        if count.is_done {
            self.follow_a_whole_count(count);
        } else if self.rows.is_empty() {
            self.rows = before.map_or_else(|| there_from_the_start(count), biggest_last_time);
        }
    }

    fn follow_a_whole_count(&mut self, count: &Count) {
        let found = biggest_first(|row| {
            let counted = counted(count, row)?;
            let bytes = whole_bytes(count, counted);
            let smallest = if row == Row::Rest { 1 } else { SMALLEST_SHOWN };
            (bytes >= smallest).then(|| told_size(row, bytes, counted.safe_bytes))
        });
        if !self.is_final {
            self.rows = found;
            self.is_final = true;
            return;
        }
        self.rows.retain(|row| found.contains(row));
        for row in found {
            if !self.rows.contains(&row) {
                self.rows.push(row);
            }
        }
    }
}

#[must_use]
pub(super) fn counted(count: &Count, row: Row) -> Option<&RowCount> {
    count.rows.iter().find(|counted| counted.id == row.id())
}

#[must_use]
pub(super) fn whole_bytes(count: &Count, counted: &RowCount) -> u64 {
    if counted.id != Row::Rest.id() {
        return counted.bytes;
    }
    let too_small = count
        .rows
        .iter()
        .filter(|other| other.bytes < SMALLEST_SHOWN);
    let too_small = too_small.filter(|other| other.id != counted.id);
    counted.bytes + too_small.map(|other| other.bytes).sum::<u64>()
}

fn told_size(row: Row, bytes: u64, safe_bytes: u64) -> u64 {
    if row.kind() == Kind::Safe {
        safe_bytes
    } else {
        bytes
    }
}

fn biggest_first(size: impl Fn(Row) -> Option<u64>) -> Vec<Row> {
    let mut sized: Vec<(Row, u64)> = ROWS
        .iter()
        .filter_map(|(row, _, _)| Some((*row, size(*row)?)))
        .collect();
    sized.sort_by_key(|(_, size)| Reverse(*size));
    sized.into_iter().map(|(row, _)| row).collect()
}

fn biggest_last_time(before: &Saved) -> Vec<Row> {
    biggest_first(|row| {
        if row == Row::UnusedSwap {
            return None;
        }
        let bytes = *before.rows.get(row.id())?;
        let told = told_size(row, bytes, before.safe_bytes(row));
        (bytes >= SMALLEST_SHOWN).then_some(told)
    })
}

fn there_from_the_start(count: &Count) -> Vec<Row> {
    let rows = ROWS.iter().map(|(row, _, _)| *row);
    rows.filter(|row| row.kind() != Kind::Look && !NOT_KNOWN_TO_BE_THERE_YET.contains(row))
        .filter(|row| counted(count, *row).is_some_and(may_be_shown))
        .collect()
}

fn may_be_shown(counted: &RowCount) -> bool {
    !counted.is_counted || counted.bytes >= SMALLEST_SHOWN
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const GB: u64 = 1_000_000_000;

    fn count(is_done: bool, rows: &[(Row, u64)]) -> Count {
        let rows = rows.iter().map(|(row, bytes)| RowCount {
            id: row.id().to_string(),
            bytes: bytes * GB,
            safe_bytes: bytes * GB,
            ..RowCount::default()
        });
        Count {
            rows: rows.collect(),
            is_done,
            ..Count::default()
        }
    }

    fn saved(rows: &[(Row, u64)]) -> Saved {
        let rows = rows.iter();
        Saved {
            rows: rows
                .map(|(row, bytes)| (row.id().to_string(), bytes * GB))
                .collect(),
            ..Saved::default()
        }
    }

    #[test]
    fn a_first_count_keeps_the_tables_order_until_it_is_whole() {
        let mut order = RowOrder::default();
        let there = [
            (Row::Trash, 0),
            (Row::Shaders, 0),
            (Row::Installers, 1),
            (Row::Projects, 1),
            (Row::Videos, 0),
            (Row::Rest, 0),
        ];
        order.follow(&count(false, &there), None);
        let at_first = [Row::Trash, Row::Shaders, Row::Videos, Row::Rest];
        assert_eq!(order.rows(), at_first);
        order.follow(&count(false, &[(Row::Videos, 9), (Row::Music, 5)]), None);
        assert_eq!(order.rows(), at_first);
        let whole = [
            (Row::Trash, 0),
            (Row::Shaders, 3),
            (Row::Installers, 1),
            (Row::Projects, 7),
            (Row::Videos, 9),
        ];
        order.follow(&count(true, &whole), None);
        assert_eq!(
            order.rows(),
            [Row::Videos, Row::Projects, Row::Shaders, Row::Installers]
        );
    }

    #[test]
    fn a_first_count_leaves_out_what_is_known_to_be_nothing() {
        let mut first = count(false, &[(Row::Trash, 0), (Row::Videos, 0), (Row::Music, 2)]);
        first.rows[1].is_counted = true;
        first.rows[2].is_counted = true;
        let mut order = RowOrder::default();
        order.follow(&first, None);
        assert_eq!(order.rows(), [Row::Trash, Row::Music]);
    }

    #[test]
    fn a_later_count_starts_from_the_last_ones_order_and_sorts_once() {
        let mut order = RowOrder::default();
        let before = saved(&[
            (Row::Videos, 4),
            (Row::Games, 9),
            (Row::Logs, 0),
            (Row::UnusedSwap, 20),
        ]);
        order.follow(&Count::default(), Some(&before));
        assert_eq!(order.rows(), [Row::Games, Row::Videos]);
        order.follow(&count(false, &[(Row::Videos, 20)]), Some(&before));
        assert_eq!(order.rows(), [Row::Games, Row::Videos]);
        order.follow(&count(true, &[(Row::Videos, 20), (Row::Games, 9)]), None);
        assert_eq!(order.rows(), [Row::Videos, Row::Games]);
        let grown = [(Row::Videos, 20), (Row::Games, 50), (Row::Music, 30)];
        order.follow(&count(true, &grown), None);
        assert_eq!(order.rows(), [Row::Videos, Row::Games, Row::Music]);
        order.follow(&count(true, &grown[1..]), None);
        assert_eq!(order.rows(), [Row::Games, Row::Music]);
    }

    #[test]
    fn a_safe_row_stands_where_what_can_go_puts_it() {
        let mut before = saved(&[(Row::AppDownloads, 9), (Row::Trash, 4)]);
        before.safe = BTreeMap::from([
            (Row::AppDownloads.id().to_string(), GB),
            (Row::Trash.id().to_string(), 4 * GB),
        ]);
        let mut order = RowOrder::default();
        order.follow(&Count::default(), Some(&before));
        assert_eq!(order.rows(), [Row::Trash, Row::AppDownloads]);
    }
}
