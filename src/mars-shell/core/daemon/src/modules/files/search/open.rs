use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::task::JoinSet;
use tokio::time::Instant;

use super::names::Names;
use super::walk::FolderWalk;
use super::{Done, Search};
use crate::util::jobs::StopOnDrop;
use crate::util::memory_info::MemoryBytes;

const NAMES_STAY_FRESH_FOR: Duration = Duration::from_secs(30);
const KEPT_BETWEEN_QUERIES: Duration = Duration::from_secs(2);
const SHARE_OF_FREE_MEMORY: u64 = 8;
const MOST_BYTES: u64 = 1 << 30;

fn most_bytes_of_names(free_memory: u64) -> usize {
    let most = (free_memory / SHARE_OF_FREE_MEMORY).min(MOST_BYTES);
    usize::try_from(most).unwrap_or(usize::MAX)
}

#[derive(Clone, PartialEq, Eq)]
pub(in super::super) struct Searched {
    pub root: PathBuf,
    pub hidden_shown: bool,
}

struct Listing {
    searched: Searched,
    stale_at: Instant,
    names: Arc<Names>,
    _walk: StopOnDrop,
}

impl Listing {
    fn start(searched: Searched, jobs: &mut JoinSet<Done>) -> Listing {
        let walk = StopOnDrop::default();
        let most_bytes = most_bytes_of_names(MemoryBytes::read().available);
        let names = Arc::new(Names::of_at_most(most_bytes));
        let (stop, collected) = (walk.flag(), Arc::clone(&names));
        let Searched { root, hidden_shown } = searched.clone();
        jobs.spawn_blocking(move || {
            FolderWalk::of(&root, hidden_shown, &collected, &stop).run();
            Done::Finished
        });
        Listing {
            searched,
            stale_at: Instant::now() + NAMES_STAY_FRESH_FOR,
            names,
            _walk: walk,
        }
    }
}

struct OpenSearch {
    search: Arc<Search>,
    hidden_shown: bool,
    _matching: StopOnDrop,
}

struct Kept {
    listing: Arc<Listing>,
    until: Instant,
}

#[derive(Default)]
pub(in super::super) struct OpenSearches {
    open: HashMap<String, OpenSearch>,
    kept: Option<Kept>,
}

impl OpenSearches {
    #[must_use]
    pub(in super::super) fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    pub(in super::super) fn open(
        &mut self,
        searched: Searched,
        search: Arc<Search>,
        jobs: &mut JoinSet<Done>,
    ) {
        let hidden_shown = searched.hidden_shown;
        let listing = self
            .kept
            .take()
            .map(|kept| kept.listing)
            .filter(|listing| listing.searched == searched)
            .unwrap_or_else(|| Arc::new(Listing::start(searched, jobs)));
        self.kept = Some(Kept {
            until: listing.stale_at,
            listing: Arc::clone(&listing),
        });
        let matched = Arc::clone(&search);
        let mut matching = StopOnDrop::default();
        let stop = matching.flag();
        matching.owns(jobs.spawn(async move {
            matched.run(&listing.names, &stop).await;
            Done::Finished
        }));
        self.open.insert(
            search.topic.clone(),
            OpenSearch {
                search,
                hidden_shown,
                _matching: matching,
            },
        );
    }

    pub(in super::super) fn show_hidden(&mut self, hidden_shown: bool, jobs: &mut JoinSet<Done>) {
        let outdated: Vec<Arc<Search>> = self
            .open
            .values()
            .filter(|open| open.hidden_shown != hidden_shown)
            .map(|open| Arc::clone(&open.search))
            .collect();
        for search in outdated {
            let searched = Searched {
                root: search.root.clone(),
                hidden_shown,
            };
            self.open(searched, search, jobs);
        }
    }

    pub(in super::super) fn close(&mut self, topic: &str) {
        self.open.remove(topic);
        if self.open.is_empty()
            && let Some(kept) = &mut self.kept
        {
            kept.until = kept.until.min(Instant::now() + KEPT_BETWEEN_QUERIES);
        }
    }

    #[must_use]
    pub(in super::super) fn forget_names_at(&self) -> Option<Instant> {
        self.kept.as_ref().map(|kept| kept.until)
    }

    pub(in super::super) fn forget_names(&mut self) {
        self.kept = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_take_an_eighth_of_the_free_memory_and_never_more_than_a_gib() {
        assert_eq!(most_bytes_of_names(1 << 30), 128 << 20);
        assert_eq!(most_bytes_of_names(64 << 30), 1 << 30);
    }
}
