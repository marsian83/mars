use std::future;

use crate::hub::{Follower, Hub};

pub(super) struct Followed {
    topics: &'static [&'static str],
    follower: Option<Follower>,
}

impl Followed {
    #[must_use]
    pub(super) const fn idle(topics: &'static [&'static str]) -> Followed {
        Followed {
            topics,
            follower: None,
        }
    }

    #[must_use]
    pub(super) fn newly_followed(&mut self, hub: &Hub, wanted: bool) -> bool {
        match (self.follower.is_some(), wanted) {
            (false, true) => {
                self.follower = Some(hub.follow(self.topics));
                true
            }
            (true, false) => {
                self.follower = None;
                false
            }
            (true, true) | (false, false) => false,
        }
    }

    pub(super) async fn changed(&mut self) {
        match &mut self.follower {
            Some(follower) => drop(follower.changed_topics().await),
            None => future::pending().await,
        }
    }
}
