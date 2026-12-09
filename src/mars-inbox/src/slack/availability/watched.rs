use std::collections::HashMap;
use std::time::Instant;

use super::dnd::Dnd;
use crate::bus::{Availability, Me};

#[derive(Default)]
pub(in crate::slack) struct Watched {
    pub(super) people: Vec<String>,
    pub(super) subscribed: Vec<String>,
    pub(super) presence: HashMap<String, String>,
    pub(super) dnd: HashMap<String, Dnd>,
    pub(super) dnd_asked: HashMap<String, Instant>,
    pub(super) dnd_refused: bool,
    pub(super) dnd_with_team: bool,
    pub(super) dnd_waits_until: Option<Instant>,
    pub(super) away_by_hand: Option<bool>,
    pub(super) told: HashMap<String, Availability>,
    pub(super) told_me: Option<Me>,
    pub(super) due: HashMap<String, i64>,
}

impl Watched {
    pub(in crate::slack) fn away_by_hand(&self) -> Option<bool> {
        self.away_by_hand
    }

    pub(in crate::slack) fn forget(&mut self) {
        *self = Watched {
            people: std::mem::take(&mut self.people),
            ..Watched::default()
        };
    }
}
