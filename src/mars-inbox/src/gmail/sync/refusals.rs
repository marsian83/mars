use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use anyhow::{Error, Result};

use super::Arrival;
use super::thread::look_at_thread;
use crate::gmail::Gm;
use crate::gmail::imap::{Declined, Session};
use crate::lock::lock;
use crate::store::Store;

const REFUSED_THREADS: &str = "refused threads";
const MOST: usize = 20;
const MOST_WITH_FOUND: usize = MOST / 2;

#[derive(Default)]
pub(crate) struct Refusals {
    waiting: BTreeMap<u64, u32>,
    now: BTreeMap<u64, u32>,
    first: Option<Error>,
}

impl Refusals {
    pub(super) fn remembered(store: &Store) -> Self {
        Self {
            waiting: parsed(&store.meta(REFUSED_THREADS).unwrap_or_default()),
            ..Self::default()
        }
    }

    pub(super) fn counted_from(mut self, newest: u32) -> Self {
        self.waiting.values_mut().for_each(|after| *after = newest);
        self
    }

    pub(super) fn waits_for(&self, chat: &str) -> bool {
        chat.parse()
            .is_ok_and(|thread: u64| self.waiting.contains_key(&thread))
    }

    pub(crate) fn add_found(gm: &Gm, thread: u64) -> Result<bool> {
        let mut waiting = Self::remembered(&gm.store).waiting;
        if waiting.contains_key(&thread) {
            return Ok(true);
        }
        if waiting.len() >= MOST_WITH_FOUND {
            return Ok(false);
        }
        waiting.insert(thread, gm.arrived_after.load(Ordering::Relaxed));
        gm.store.set_meta(REFUSED_THREADS, &written(&waiting))?;
        Ok(true)
    }

    pub(super) fn waiting(&self) -> Vec<u64> {
        self.waiting.keys().copied().collect()
    }

    pub(crate) async fn look_at(
        &mut self,
        gm: &Gm,
        session: &mut Session,
        thread: u64,
        arrival: Arrival,
    ) -> Result<()> {
        if self.now.contains_key(&thread) {
            return Ok(());
        }
        let newest = gm.arrived_after.load(Ordering::Relaxed);
        let after = self.arrived_after(thread, newest);
        gm.arrived_after.store(after, Ordering::Relaxed);
        let looked = look_at_thread(gm, session, thread, arrival).await;
        gm.arrived_after.store(newest, Ordering::Relaxed);
        if self.note(thread, after, looked)? {
            lock(&gm.inbox).looked_at(thread);
        }
        Ok(())
    }

    pub(super) fn remember(&self, store: &Store) -> Result<()> {
        let threads = written(&self.now);
        if store.meta(REFUSED_THREADS).unwrap_or_default() != threads {
            store.set_meta(REFUSED_THREADS, &threads)?;
        }
        Ok(())
    }

    pub(super) fn first(self) -> Option<Error> {
        self.first
    }

    fn arrived_after(&self, thread: u64, newest: u32) -> u32 {
        self.waiting.get(&thread).copied().unwrap_or(newest)
    }

    fn note(&mut self, thread: u64, after: u32, looked: Result<()>) -> Result<bool> {
        let Err(e) = looked else {
            return Ok(true);
        };
        if !e.is::<Declined>() || self.now.len() == MOST {
            return Err(e);
        }
        self.now.insert(thread, after);
        self.first
            .get_or_insert_with(|| e.context(format!("thread {thread}")));
        Ok(false)
    }
}

fn parsed(kept: &str) -> BTreeMap<u64, u32> {
    kept.split(' ')
        .filter_map(|entry| {
            let (thread, after) = entry.split_once(':')?;
            Some((thread.parse().ok()?, after.parse().ok()?))
        })
        .collect()
}

fn written(threads: &BTreeMap<u64, u32>) -> String {
    let entries: Vec<String> = threads
        .iter()
        .map(|(thread, after)| format!("{thread}:{after}"))
        .collect();
    entries.join(" ")
}

#[cfg(test)]
mod tests;
