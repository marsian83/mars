use std::collections::{HashMap, HashSet};

use crate::gmail::imap;

const MOST: usize = 1000;
const SPARE: usize = 100;

#[derive(Default)]
pub(crate) struct Tail {
    mails: HashMap<u32, u64>,
    floor: u32,
    left: HashSet<u64>,
}

impl Tail {
    pub(super) fn criteria(&self) -> String {
        let inbox = imap::gmail_search("in:inbox");
        match self.floor {
            0 => inbox,
            floor => format!("UID {floor}:* {inbox}"),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.mails.is_empty()
    }

    pub(super) fn left(&self) -> Vec<u64> {
        self.left.iter().copied().collect()
    }

    pub(super) fn has_left(&mut self, threads: impl IntoIterator<Item = u64>) {
        self.left.extend(threads);
    }

    pub(super) fn looked_at(&mut self, thread: u64) {
        self.left.remove(&thread);
    }

    pub(super) fn all_looked_at(&mut self) {
        self.left.clear();
    }

    pub(super) fn ran_short(&mut self, found: &[u32]) -> bool {
        let short = self.floor > 0 && self.reached(found).len() < MOST;
        if short {
            self.floor = 0;
        }
        short
    }

    pub(super) fn unknown(&self, found: &[u32]) -> Vec<u32> {
        newest(self.reached(found))
            .iter()
            .filter(|uid| !self.mails.contains_key(uid))
            .copied()
            .collect()
    }

    pub(super) fn slide(
        &mut self,
        found: &[u32],
        fetched: impl IntoIterator<Item = (u32, u64)>,
    ) -> Vec<u64> {
        let reached = self.reached(found);
        let tail = newest(reached);
        self.mails.extend(fetched);
        let gone = self
            .mails
            .iter()
            .filter(|(uid, _)| reached.binary_search(uid).is_err())
            .map(|(_, thread)| *thread);
        self.left.extend(gone);
        let mut threads = Vec::new();
        for uid in reached.iter().rev() {
            if let Some(thread) = self.mails.get(uid)
                && !threads.contains(thread)
            {
                threads.push(*thread);
            }
        }
        self.mails.retain(|uid, _| tail.binary_search(uid).is_ok());
        let past_spare = reached.len().saturating_sub(MOST + SPARE);
        if past_spare > 0 {
            self.floor = reached[past_spare];
        }
        threads
    }

    fn reached<'a>(&self, found: &'a [u32]) -> &'a [u32] {
        &found[found.partition_point(|uid| *uid < self.floor)..]
    }
}

fn newest(uids: &[u32]) -> &[u32] {
    &uids[uids.len().saturating_sub(MOST)..]
}

#[cfg(test)]
mod tests;
