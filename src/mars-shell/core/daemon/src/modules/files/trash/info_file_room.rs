use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const TRASHED_TOGETHER: usize = 128;
const OPEN_IN_ALL_BATCHES: usize = 256;

#[derive(Clone, Default)]
pub(crate) struct InfoFileRoom(Arc<Taken>);

#[derive(Default)]
struct Taken {
    batches: AtomicUsize,
    info_files: AtomicUsize,
}

impl InfoFileRoom {
    #[must_use]
    pub(crate) fn for_batch_of(&self, items_left: usize) -> BatchRoom {
        let batches = self.0.batches.fetch_add(1, Ordering::SeqCst) + 1;
        let fair_share = OPEN_IN_ALL_BATCHES / batches;
        let most = items_left.min(TRASHED_TOGETHER).min(fair_share);
        let mut items = 1;
        self.0
            .info_files
            .update(Ordering::SeqCst, Ordering::SeqCst, |taken| {
                items = most.min(OPEN_IN_ALL_BATCHES.saturating_sub(taken)).max(1);
                taken + items
            });
        BatchRoom {
            shared: self.clone(),
            items,
        }
    }
}

pub(crate) struct BatchRoom {
    shared: InfoFileRoom,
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
        let taken = &self.shared.0;
        taken.info_files.fetch_sub(self.items, Ordering::SeqCst);
        taken.batches.fetch_sub(1, Ordering::SeqCst);
    }
}
