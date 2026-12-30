use std::collections::{HashMap, HashSet};

use crate::gmail::imap;

const MOST: usize = 1000;
const REFILL_BELOW: usize = 900;

#[derive(Default)]
pub(crate) struct Tail {
    mails: HashMap<u32, u64>,
    floor: u32,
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
    ) -> (Vec<u64>, HashSet<u64>) {
        let reached = self.reached(found);
        let tail = newest(reached);
        self.mails.extend(fetched);
        let left = self
            .mails
            .iter()
            .filter(|(uid, _)| reached.binary_search(uid).is_err())
            .map(|(_, thread)| *thread)
            .collect();
        let mut threads = Vec::new();
        for uid in tail.iter().rev() {
            if let Some(thread) = self.mails.get(uid)
                && !threads.contains(thread)
            {
                threads.push(*thread);
            }
        }
        self.mails.retain(|uid, _| tail.binary_search(uid).is_ok());
        let older_left_out = self.floor > 0 || reached.len() > MOST;
        self.floor = match tail.first() {
            Some(&lowest) if older_left_out && tail.len() >= REFILL_BELOW => lowest,
            _ => 0,
        };
        (threads, left)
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
