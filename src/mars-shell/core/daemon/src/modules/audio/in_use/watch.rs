use std::future;
use std::mem;

use serde_json::{Value, json};
use tokio::task::JoinSet;
use tokio::time::Instant;

use super::super::pw::Model;
use super::lineages::Lineages;
use super::look::{self, Look};
use super::microphones;
use super::reading::{self, Reading};
use crate::util::viewers::{Moment, UseBoard};

#[derive(Default)]
pub(in super::super) struct InUseWatch {
    readings: Vec<Reading>,
    lineages: Lineages,
    board: UseBoard,
    listed_readers: Vec<u32>,
    looking: JoinSet<Look>,
    look_again: bool,
}

impl InUseWatch {
    pub(in super::super) fn follow(&mut self, model: &Model) {
        let readings = reading::readings(model);
        if readings == self.readings {
            return;
        }
        self.lineages.follow(&readings);
        self.readings = readings;
        if self.readings.is_empty() {
            return self.nothing_read();
        }
        self.look_again = !self.looking.is_empty();
        if !self.look_again {
            self.look();
        }
    }

    fn look(&mut self) {
        let lineages = self.lineages.by_pid().clone();
        self.looking
            .spawn(look::look(self.readings.clone(), lineages));
    }

    fn nothing_read(&mut self) {
        self.looking = JoinSet::new();
        self.look_again = false;
        self.listed_readers.clear();
        self.board.update(&[], Moment::now());
    }

    pub(in super::super) async fn found(&mut self) {
        let Some(looked) = self.looking.join_next().await else {
            return future::pending().await;
        };
        let looked = looked.expect("a look never panics");
        self.board.update(&looked.uses, Moment::now());
        self.listed_readers = looked.listed_readers;
        if mem::take(&mut self.look_again) {
            self.look();
        }
    }

    #[must_use]
    pub(in super::super) fn microphones(&self, model: &Model, default: Option<u32>) -> Vec<u32> {
        let live: Vec<u32> = self
            .listed_readers
            .iter()
            .copied()
            .filter(|node| self.readings.iter().any(|reading| reading.node == *node))
            .collect();
        microphones::microphones(model, &live, default)
    }

    #[must_use]
    pub(in super::super) fn next_deadline(&self) -> Option<Instant> {
        self.board.next_deadline()
    }

    pub(in super::super) fn expire(&mut self) {
        self.board.expire(Instant::now());
    }

    #[must_use]
    pub(in super::super) fn view(&self, muted: bool) -> Value {
        json!({"apps": self.board.apps(), "recent": self.board.recent(), "muted": muted})
    }
}

#[must_use]
pub(in super::super) fn nothing_in_use() -> Value {
    json!({"apps": [], "recent": [], "muted": false})
}
