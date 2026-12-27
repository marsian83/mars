use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::fitted::Fit;
use super::games::{SAVES, STEAM};
use super::removable::Removable;
use super::rows::{Kind, Row};
use crate::util::disk_space::DiskSpace;

const MOST_ITEMS: usize = 8;
const MOST_ITEMS_TO_LOOK_AT: usize = 100;
const MOST_NAMES: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in super::super) struct Space {
    pub(in super::super) total: u64,
    pub(in super::super) used: u64,
    pub(in super::super) free: u64,
    pub(in super::super) kept_back: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in super::super) struct RowCount {
    pub(in super::super) id: String,
    pub(in super::super) bytes: u64,
    pub(in super::super) safe_bytes: u64,
    pub(in super::super) used_by: Vec<String>,
    pub(in super::super) items: usize,
    pub(in super::super) names: Vec<String>,
    pub(in super::super) is_counted: bool,
    #[serde(default)]
    pub(in super::super) asks_first: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in super::super) struct Item {
    pub(in super::super) id: String,
    pub(in super::super) name: String,
    pub(in super::super) bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in super::super) at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in super::super) path: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(in super::super) on_another_drive: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in super::super) struct Count {
    pub(in super::super) space: Space,
    pub(in super::super) rows: Vec<RowCount>,
    pub(in super::super) inside: BTreeMap<String, Vec<Item>>,
    pub(in super::super) folders: BTreeMap<String, String>,
    pub(in super::super) is_done: bool,
    pub(in super::super) may_free_less: bool,
    #[serde(default)]
    pub(in super::super) removable: BTreeMap<String, Vec<Removable>>,
}

impl From<DiskSpace> for Space {
    fn from(disk: DiskSpace) -> Space {
        Space {
            total: disk.total,
            used: disk.used(),
            free: disk.free,
            kept_back: 0,
        }
    }
}

impl Count {
    #[must_use]
    pub(in super::super) fn not_begun(space: Space) -> Count {
        Count {
            space,
            ..Count::default()
        }
    }

    #[must_use]
    pub(in super::super) fn counted_bytes(&self) -> u64 {
        let counted: u64 = self.rows.iter().map(|row| row.bytes).sum();
        counted.min(self.space.used)
    }

    #[must_use]
    pub(in super::super) fn asks_first(&self, row: Row) -> bool {
        let mut rows = self.rows.iter();
        rows.any(|counted| counted.id == row.id() && counted.asks_first)
    }

    #[must_use]
    pub(in super::super) fn has_something_safe(&self, row: Row) -> bool {
        let mut rows = self.rows.iter();
        rows.any(|counted| counted.id == row.id() && counted.safe_bytes > 0)
    }

    #[must_use]
    pub(in super::super) fn asked_about(&self, row: Row) -> String {
        let folders = self.removable.get(row.id()).into_iter().flatten();
        let mut folders: Vec<_> = folders
            .map(|seen| (&seen.folder, seen.item.inode))
            .collect();
        folders.sort();
        let mut hasher = DefaultHasher::new();
        folders.hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }

    #[must_use]
    pub(in super::super) fn asked_names(&self, row: Row, home: &Path) -> Vec<String> {
        let seen = self.removable.get(row.id()).into_iter().flatten();
        let projects: BTreeSet<&Path> = seen.filter_map(Removable::project).collect();
        let in_use = self.rows.iter().filter(|counted| counted.id == row.id());
        let in_use = in_use.flat_map(|counted| counted.used_by.iter().cloned());
        let mut taken: Vec<String> = in_use.collect();
        taken.extend(projects.iter().map(|project| short_name(project)));
        let names = projects.iter().map(|project| {
            let name = short_name(project);
            if taken.iter().filter(|other| **other == name).count() == 1 {
                return name;
            }
            project.strip_prefix(home).map_or_else(
                |_| project.display().to_string(),
                |inside| format!("~/{}", inside.display()),
            )
        });
        let mut names: Vec<String> = names.collect();
        names.sort();
        names
    }

    pub(in super::super) fn is_rid_of(&mut self, row: Row, space: Option<DiskSpace>) {
        if let Some(space) = space {
            self.space.free = space.free;
            self.space.used = space.used();
        }
        if let Some(row) = self.rows.iter_mut().find(|counted| counted.id == row.id()) {
            row.bytes = row.bytes.saturating_sub(row.safe_bytes);
            row.safe_bytes = 0;
        }
        self.removable.remove(row.id());
    }
}

#[derive(Default)]
struct Sums {
    bytes: u64,
    safe: u64,
    used_by: Vec<String>,
    is_counted: bool,
    asks_first: bool,
    items: BTreeMap<String, Item>,
}

#[derive(Default)]
pub(super) struct Report {
    rows: BTreeMap<Row, Sums>,
}

impl Report {
    fn row(&mut self, row: Row) -> &mut Sums {
        self.rows.entry(row).or_default()
    }

    pub(super) fn add(&mut self, row: Row, bytes: u64, safe: u64) {
        let sums = self.row(row);
        sums.bytes += bytes;
        sums.safe += safe;
    }

    pub(super) fn moves(&mut self, row: Row, item: Option<&str>, bytes: u64) {
        let sums = self.row(row);
        sums.bytes = sums.bytes.saturating_sub(bytes);
        if let Some(item) = item.and_then(|item| sums.items.get_mut(&item_id(row, item))) {
            item.bytes = item.bytes.saturating_sub(bytes);
        }
    }

    pub(super) fn is_used_by(&mut self, row: Row, name: &str) {
        let sums = self.row(row);
        if !sums.used_by.iter().any(|known| known == name) {
            sums.used_by.push(name.to_string());
        }
    }

    pub(super) fn is_counted(&mut self, row: Row) {
        self.row(row).is_counted = true;
    }

    pub(super) fn asks_first(&mut self, row: Row) {
        self.row(row).asks_first = true;
    }

    pub(super) fn item(&mut self, row: Row, item: Item) {
        let items = &mut self.row(row).items;
        items
            .entry(item.id.clone())
            .and_modify(|known| known.bytes += item.bytes)
            .or_insert(item);
    }

    #[must_use]
    pub(super) fn finished(mut self, space: Space, is_done: bool) -> Count {
        self.add(Row::KeptBack, space.kept_back, 0);
        self.is_counted(Row::KeptBack);
        let sizes: Vec<(Row, u64)> = self
            .rows
            .iter()
            .map(|(row, sums)| (*row, sums.bytes))
            .collect();
        let fit = Fit::of(&sizes, space.used);
        let known: u64 = sizes
            .iter()
            .map(|(row, bytes)| fit.fitted(*row, *bytes))
            .sum();
        let rest = space.used.saturating_sub(known);
        let mut rows = Vec::new();
        let mut inside = BTreeMap::new();
        for (row, sums) in self.rows {
            let fitted = |bytes| fit.fitted(row, bytes);
            let items = sums
                .items
                .values()
                .filter(|item| is_one_of_its_things(item));
            let items = items.count();
            let biggest = biggest(
                row,
                sums.items.into_values().map(|item| Item {
                    bytes: if item.on_another_drive {
                        item.bytes
                    } else {
                        fitted(item.bytes)
                    },
                    ..item
                }),
            );
            rows.push(RowCount {
                id: row.id().to_string(),
                bytes: fitted(sums.bytes),
                safe_bytes: fitted(sums.safe),
                used_by: sums.used_by,
                items,
                names: names(row, &biggest),
                is_counted: sums.is_counted || is_done,
                asks_first: sums.asks_first,
            });
            if !biggest.is_empty() {
                inside.insert(row.id().to_string(), biggest);
            }
        }
        rows.push(RowCount {
            id: Row::Rest.id().to_string(),
            bytes: if is_done { rest } else { 0 },
            is_counted: is_done,
            ..RowCount::default()
        });
        Count {
            space,
            rows,
            inside,
            is_done,
            ..Count::default()
        }
    }
}

fn short_name(project: &Path) -> String {
    let name = project.file_name().unwrap_or(project.as_os_str());
    name.to_string_lossy().into_owned()
}

#[must_use]
pub(super) fn item_id(row: Row, item: &str) -> String {
    match row {
        Row::Projects => item.to_string(),
        _ => item.to_lowercase(),
    }
}

fn biggest(row: Row, items: impl Iterator<Item = Item>) -> Vec<Item> {
    let most = match row {
        _ if row.kind() == Kind::Look => MOST_ITEMS_TO_LOOK_AT,
        _ => MOST_ITEMS,
    };
    let mut items: Vec<Item> = items.filter(|item| item.bytes > 0).collect();
    items.sort_by(|one, other| other.bytes.cmp(&one.bytes).then(one.id.cmp(&other.id)));
    items.truncate(most);
    items
}

fn is_one_of_its_things(item: &Item) -> bool {
    item.bytes > 0 && !item.on_another_drive && ![SAVES, STEAM].contains(&item.id.as_str())
}

fn names(row: Row, biggest: &[Item]) -> Vec<String> {
    let says_them = matches!(
        row,
        Row::ProjectDownloads | Row::CodingTools | Row::AiModels
    );
    let names = biggest.iter().filter(|_| says_them);
    names
        .take(MOST_NAMES)
        .map(|item| item.name.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    #[test]
    fn the_rows_always_add_up_to_what_is_used() {
        for videos in [10, 95, 400] {
            let mut report = Report::default();
            report.add(Row::Videos, videos * GB, 0);
            report.add(Row::Apps, 20 * GB, 0);
            let space = Space {
                total: 200 * GB,
                used: 100 * GB,
                free: 100 * GB,
                kept_back: 5 * GB,
            };
            let count = report.finished(space, true);
            let sum: u64 = count.rows.iter().map(|row| row.bytes).sum();
            assert_eq!(sum, 100 * GB, "{videos}");
        }
    }
}
