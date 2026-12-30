use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const TRASHED_TOGETHER: usize = 128;
const OPEN_IN_ALL_BATCHES: usize = 256;

#[derive(Clone, Default)]
pub(crate) struct InfoFileRoom {
    taken: Arc<AtomicUsize>,
}

impl InfoFileRoom {
    #[must_use]
    pub(crate) fn for_batch_of(&self, items_left: usize) -> BatchRoom {
        let most = items_left.min(TRASHED_TOGETHER);
        let half_of_the_rest = |taken: usize| {
            most.min(OPEN_IN_ALL_BATCHES.saturating_sub(taken) / 2)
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
