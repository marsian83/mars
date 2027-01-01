use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use rustix::process::{Resource, getrlimit};

const TRASHED_TOGETHER: usize = 128;
const MOST_OPEN_IN_ALL_BATCHES: usize = 256;
const SHARE_OF_OPEN_FILES: usize = 4;

#[derive(Clone)]
pub(crate) struct InfoFileRoom {
    open_in_all_batches: usize,
    taken: Arc<AtomicUsize>,
}

impl Default for InfoFileRoom {
    fn default() -> InfoFileRoom {
        InfoFileRoom::within(getrlimit(Resource::Nofile).current)
    }
}

impl InfoFileRoom {
    #[must_use]
    fn within(most_open_files: Option<u64>) -> InfoFileRoom {
        let share = most_open_files
            .and_then(|most| usize::try_from(most).ok())
            .map_or(MOST_OPEN_IN_ALL_BATCHES, |most| most / SHARE_OF_OPEN_FILES);
        InfoFileRoom {
            open_in_all_batches: share.min(MOST_OPEN_IN_ALL_BATCHES),
            taken: Arc::default(),
        }
    }

    #[must_use]
    pub(crate) fn for_batch_of(&self, items_left: usize) -> BatchRoom {
        let most = items_left.min(TRASHED_TOGETHER);
        let half_of_the_rest = |taken: usize| {
            most.min(self.open_in_all_batches.saturating_sub(taken) / 2)
                .max(1)
        };
        let taken = self
            .taken
            .update(Ordering::SeqCst, Ordering::SeqCst, |taken| {
                taken + half_of_the_rest(taken)
            });
        BatchRoom {
            room: self.clone(),
            items: half_of_the_rest(taken),
        }
    }
}

pub(crate) struct BatchRoom {
    room: InfoFileRoom,
    items: usize,
}

impl BatchRoom {
    #[must_use]
    pub(crate) fn items(&self) -> usize {
        self.items
    }
}

impl Drop for BatchRoom {
    fn drop(&mut self) {
        self.room.taken.fetch_sub(self.items, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_open_at_most_a_quarter_of_the_files_the_process_may_open() {
        let first_batches = |most_open_files| {
            let room = InfoFileRoom::within(most_open_files);
            let batches = [300, 300, 300].map(|items| room.for_batch_of(items));
            batches.each_ref().map(BatchRoom::items)
        };

        assert_eq!(first_batches(Some(256)), [32, 16, 8]);
        assert_eq!(first_batches(Some(1024)), [128, 64, 32]);
        assert_eq!(first_batches(Some(524_288)), [128, 64, 32]);
        assert_eq!(first_batches(None), [128, 64, 32]);
    }
}
