use std::array;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::{BuildHasher, RandomState};
use std::mem;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rustix::fs::Stat;

use super::rows::{ROWS, Row};

const SHARDS: usize = 16;
const BLOCK_BYTES: u64 = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Row(Row),
    Build(u64),
}

#[derive(Debug)]
pub(super) struct Slot {
    pub(super) row: Row,
    pub(super) item: Option<String>,
    group: Group,
    bytes: AtomicU64,
    tied: AtomicU64,
}

impl Slot {
    #[must_use]
    pub(super) fn new(row: Row, item: Option<String>) -> Slot {
        Slot {
            row,
            item,
            group: Group::Row(row),
            bytes: AtomicU64::new(0),
            tied: AtomicU64::new(0),
        }
    }

    #[must_use]
    pub(super) fn of_a_build(number: u64, belongs_to: &Slot) -> Slot {
        Slot {
            group: Group::Build(number),
            ..Slot::new(belongs_to.row, belongs_to.item.clone())
        }
    }

    pub(super) fn add(&self, bytes: u64) {
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    pub(super) fn add_tied(&self, bytes: u64) {
        self.tied.fetch_add(bytes, Ordering::Relaxed);
    }

    #[must_use]
    pub(super) fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    #[must_use]
    pub(super) fn tied(&self) -> u64 {
        self.tied.load(Ordering::Relaxed)
    }

    #[must_use]
    fn may_be_removed(&self) -> bool {
        matches!(self.group, Group::Build(_)) || self.row.is_safe()
    }
}

#[must_use]
pub(super) fn bytes_on_disk(stat: &Stat) -> u64 {
    u64::try_from(stat.st_blocks).unwrap_or_default() * BLOCK_BYTES
}

struct Linked {
    bytes: u64,
    names_left: u64,
    first: Arc<Slot>,
    others: Vec<Arc<Slot>>,
}

impl Linked {
    fn seen_in(&mut self, slot: &Arc<Slot>) -> bool {
        self.names_left = self.names_left.saturating_sub(1);
        let is_known = self.first.group == slot.group
            || self.others.iter().any(|other| other.group == slot.group);
        if !is_known {
            self.others.push(Arc::clone(slot));
        }
        !is_known
    }

    fn settle(self) {
        let owner = self
            .others
            .iter()
            .chain([&self.first])
            .min_by_key(|slot| (slot.may_be_removed(), slot.row))
            .unwrap_or(&self.first);
        let goes_with_its_folder = self.others.is_empty() && self.names_left == 0;
        if goes_with_its_folder || !owner.may_be_removed() {
            owner.add(self.bytes);
        } else {
            owner.add_tied(self.bytes);
        }
    }
}

type Shard = Mutex<HashMap<(u64, u64), Linked>>;

pub(super) struct LinkedFiles {
    shards: [Shard; SHARDS],
    waiting: [AtomicUsize; ROWS.len()],
    hasher: RandomState,
}

impl LinkedFiles {
    #[must_use]
    pub(super) fn new() -> LinkedFiles {
        LinkedFiles {
            shards: Default::default(),
            waiting: array::from_fn(|_| AtomicUsize::new(0)),
            hasher: RandomState::new(),
        }
    }

    pub(super) fn seen(&self, stat: &Stat, slot: &Arc<Slot>) {
        let id = (stat.st_dev, stat.st_ino);
        let shard = usize::try_from(self.hasher.hash_one(id) % SHARDS as u64).unwrap_or_default();
        let mut files = self.shards[shard]
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let complete = match files.entry(id) {
            Entry::Vacant(place) => {
                self.now_waits(slot.row);
                place.insert(Linked {
                    bytes: bytes_on_disk(stat),
                    names_left: stat.st_nlink.saturating_sub(1),
                    first: Arc::clone(slot),
                    others: Vec::new(),
                });
                None
            }
            Entry::Occupied(mut known) => {
                if known.get_mut().seen_in(slot) {
                    self.now_waits(slot.row);
                }
                (known.get().names_left == 0).then(|| known.remove())
            }
        };
        drop(files);
        if let Some(complete) = complete {
            self.settle(complete);
        }
    }

    fn now_waits(&self, row: Row) {
        self.waiting[row as usize].fetch_add(1, Ordering::AcqRel);
    }

    #[must_use]
    pub(super) fn wait_for(&self, row: Row) -> bool {
        self.waiting[row as usize].load(Ordering::Acquire) > 0
    }

    fn settle(&self, file: Linked) {
        let rows: Vec<Row> = [&file.first]
            .into_iter()
            .chain(&file.others)
            .map(|slot| slot.row)
            .collect();
        file.settle();
        for row in rows {
            self.waiting[row as usize].fetch_sub(1, Ordering::AcqRel);
        }
    }

    pub(super) fn settle_the_rest(&self) {
        for shard in &self.shards {
            let files = mem::take(&mut *shard.lock().unwrap_or_else(PoisonError::into_inner));
            for file in files.into_values() {
                self.settle(file);
            }
        }
    }
}
