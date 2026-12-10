use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use super::viewer::Viewer;
use crate::util::now_s;

pub const HOLD: Duration = Duration::from_secs(3);
const RECENT_FOR: Duration = Duration::from_mins(10);
const RECENT_MOST: usize = 5;

#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub at: Instant,
    pub wall: f64,
}

impl Moment {
    #[must_use]
    pub fn now() -> Moment {
        Moment {
            at: Instant::now(),
            wall: now_s(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Took {
    Picture,
    Longer,
}

#[derive(Debug)]
struct Recent {
    viewer: Viewer,
    ended: Moment,
    took: Took,
}

#[derive(Debug, Default)]
pub struct RecentViewers(Vec<Recent>);

impl RecentViewers {
    pub fn remember(&mut self, viewer: &Viewer, ended: Moment, took: Took) {
        self.0.retain(|recent| recent.viewer.key != viewer.key);
        self.0.insert(
            0,
            Recent {
                viewer: viewer.clone(),
                ended,
                took,
            },
        );
        self.0.truncate(RECENT_MOST);
    }

    pub fn expire(&mut self, now: Instant) {
        self.0.retain(|recent| now < recent.ended.at + RECENT_FOR);
    }

    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        self.0
            .iter()
            .map(|recent| recent.ended.at + RECENT_FOR)
            .min()
    }

    #[must_use]
    pub fn view(&self) -> Vec<Value> {
        self.0
            .iter()
            .map(|recent| {
                json!({
                    "key": recent.viewer.key, "name": recent.viewer.name,
                    "icon": recent.viewer.icon, "at": recent.ended.wall,
                    "picture": recent.took == Took::Picture,
                })
            })
            .collect()
    }
}
