use std::collections::BTreeSet;

use tokio::sync::mpsc;

pub(super) struct FollowedTopics {
    pub(super) names: BTreeSet<String>,
    pub(super) changes: mpsc::UnboundedSender<String>,
}

impl FollowedTopics {
    fn mark(&self, topic: &str) {
        if self.names.contains(topic) {
            drop(self.changes.send(topic.to_string()));
        }
    }
}

pub struct Follower {
    pub(super) changes: mpsc::UnboundedReceiver<String>,
}

impl Follower {
    pub async fn changed_topics(&mut self) -> BTreeSet<String> {
        let mut changed = BTreeSet::new();
        if let Some(first) = self.changes.recv().await {
            changed.insert(first);
        }
        while let Ok(topic) = self.changes.try_recv() {
            changed.insert(topic);
        }
        changed
    }
}

pub(super) fn followed(followers: &[FollowedTopics], topic: &str) {
    for follower in followers {
        follower.mark(topic);
    }
}
