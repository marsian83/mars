use std::collections::HashMap;

use super::reading::Reading;
use crate::util::process_stat::{self, Ancestor};

#[derive(Debug, Default)]
pub(super) struct Lineages(HashMap<u32, Vec<Ancestor>>);

impl Lineages {
    pub(super) fn follow(&mut self, readings: &[Reading]) {
        let reading_now: Vec<u32> = readings
            .iter()
            .filter_map(|reading| reading.client_pid)
            .collect();
        self.0.retain(|pid, _| reading_now.contains(pid));
        for pid in reading_now {
            self.0
                .entry(pid)
                .or_insert_with(|| process_stat::lineage(pid));
        }
    }

    #[must_use]
    pub(super) fn by_pid(&self) -> &HashMap<u32, Vec<Ancestor>> {
        &self.0
    }
}
