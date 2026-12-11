use std::collections::HashMap;
use std::time::Duration;

use tokio::time;
use tokio::time::Instant;

const ANSWER_LIMIT: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(crate) struct Replies {
    unanswered: HashMap<(String, String), Instant>,
}

impl Replies {
    pub(crate) fn sent(&mut self, device: &str, key: &str) {
        self.unanswered.insert(
            (device.to_owned(), key.to_owned()),
            Instant::now() + ANSWER_LIMIT,
        );
    }

    pub(crate) fn answered(&mut self, device: &str, key: &str) {
        self.unanswered.remove(&(device.to_owned(), key.to_owned()));
    }

    pub(crate) async fn next_overdue(&mut self) -> (String, String) {
        let next = self
            .unanswered
            .iter()
            .min_by_key(|(_, due)| **due)
            .map(|(reply, due)| (reply.clone(), *due));
        let Some((reply, due)) = next else {
            return std::future::pending().await;
        };
        time::sleep_until(due).await;
        self.unanswered.remove(&reply);
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn only_a_reply_left_unanswered_comes_due() {
        let mut replies = Replies::default();
        replies.sent("phone", "answered");
        replies.sent("phone", "lost");
        replies.answered("phone", "answered");
        let due = replies.next_overdue().await;
        assert_eq!(due, ("phone".to_owned(), "lost".to_owned()));
        let quiet = time::timeout(ANSWER_LIMIT * 2, replies.next_overdue()).await;
        assert!(quiet.is_err());
    }
}
