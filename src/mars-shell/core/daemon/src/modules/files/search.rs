mod best;
mod names;
mod open;
mod walk;

use std::cmp::Reverse;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time;

use super::Done;
use super::filter::RowFilter;
use super::listing::Readers;
use super::mime::MimeDb;
use super::recent::Found;
use super::special::SpecialDirs;
use super::thumbs::ThumbnailCache;
use crate::hub::Hub;
use crate::util::jobs::StopFlag;
use best::{Best, MOST_RESULTS, query_pattern};
use names::{Likelihood, Names, Reach};
pub(super) use open::{OpenSearches, Searched};

const PUBLISH_EVERY: Duration = Duration::from_millis(100);

pub(super) struct Search {
    pub topic: String,
    pub root: PathBuf,
    pub query: String,
    pub filter: RowFilter,
    pub mime: Arc<MimeDb>,
    pub hub: Hub,
}

struct Hit {
    likelihood: Likelihood,
    found: Found,
}

fn ordered_rows(mut hits: Vec<Hit>, filter: &RowFilter, mime: &MimeDb) -> Vec<Value> {
    let order = |hit: &Hit| {
        let entry = &hit.found.entry;
        (hit.likelihood, !entry.is_folder(), Reverse(entry.modified))
    };
    hits.sort_by(|a, b| {
        order(a)
            .cmp(&order(b))
            .then_with(|| a.found.folder.cmp(&b.found.folder))
            .then_with(|| a.found.entry.file_name.cmp(&b.found.entry.file_name))
    });
    let special = SpecialDirs::read();
    hits.iter()
        .map(|hit| {
            let mut row = hit.found.row(filter, mime);
            special.mark(&mut row);
            row
        })
        .collect()
}

fn last_row(reach: Option<Reach>, left_out_some: bool) -> Option<Value> {
    match reach {
        None => Some(json!({"id": "", "walking": true})),
        Some(Reach::Capped) => Some(json!({"id": "", "capped": true})),
        Some(Reach::Whole) if left_out_some => Some(json!({"id": "", "closest": MOST_RESULTS})),
        Some(Reach::Whole) => None,
    }
}

impl Search {
    async fn run(self, names: &Arc<Names>, stop: &StopFlag) {
        let pattern = query_pattern(&self.query).filter(|_| !self.query.is_empty());
        let Some(pattern) = pattern else {
            self.hub.set_list(&self.topic, Vec::new());
            return;
        };
        let search = Arc::new(self);
        let mut walk_end = names.reach();
        let mut reach = *walk_end.borrow();
        let mut best = Best::of(pattern);
        let mut waited = false;
        loop {
            let (search, names, stop) = (Arc::clone(&search), Arc::clone(names), stop.clone());
            let read = tokio::task::spawn_blocking(move || {
                best.read_new(&names, &stop);
                if waited || reach.is_some() || !best.is_empty() {
                    search.publish(&best, reach, &stop);
                }
                best
            });
            match read.await {
                Ok(read) => best = read,
                Err(error) => return log::warn!("files: search failed: {error}"),
            }
            if reach.is_some() {
                return;
            }
            reach = time::timeout(PUBLISH_EVERY, walk_end.wait_for(Option::is_some))
                .await
                .ok()
                .and_then(Result::ok)
                .and_then(|reach| *reach);
            waited = true;
        }
    }

    fn publish(&self, best: &Best, reach: Option<Reach>, stop: &StopFlag) {
        let thumbs = ThumbnailCache::shared();
        let readers = Readers {
            mime: &self.mime,
            thumbs: &thumbs,
        };
        let hits = best
            .paths()
            .take_while(|_| !stop.is_set())
            .filter_map(|(likelihood, below)| {
                let path = self.root.join(below);
                let folder = path.parent()?;
                let entry = readers.entry(folder, path.file_name()?).ok()?;
                let found = Found {
                    folder: folder.to_path_buf(),
                    entry,
                };
                Some(Hit { likelihood, found })
            })
            .collect();
        let mut rows = ordered_rows(hits, &self.filter, &self.mime);
        rows.extend(last_row(reach, best.left_out_some()));
        if !stop.is_set() {
            self.hub.set_list(&self.topic, rows);
        }
    }
}
