use std::collections::HashMap;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_millis(400);
const BURST: f64 = 4.0;
const HISTORY_GAP: Duration = Duration::from_millis(1200);
const SLOW_GAP: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub(super) struct Bucket {
    tokens: f64,
    at: Instant,
    hold: Option<Instant>,
    last: HashMap<&'static str, Instant>,
}

fn spacing(method: &str) -> Option<(&'static str, Duration)> {
    match method {
        "conversations.history" | "conversations.replies" => Some(("history", HISTORY_GAP)),
        "conversations.list" => Some(("conversations.list", SLOW_GAP)),
        "conversations.members" => Some(("conversations.members", SLOW_GAP)),
        "users.conversations" => Some(("users.conversations", SLOW_GAP)),
        "emoji.list" => Some(("emoji.list", SLOW_GAP)),
        "users.channelSections.list" => Some(("users.channelSections.list", SLOW_GAP)),
        "subscriptions.thread.getView" => Some(("subscriptions.thread.getView", SLOW_GAP)),
        "client.userBoot" => Some(("client.userBoot", SLOW_GAP)),
        "client.counts" => Some(("client.counts", SLOW_GAP)),
        "dnd.teamInfo" => Some(("dnd.teamInfo", SLOW_GAP)),
        _ => None,
    }
}

impl Bucket {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            tokens: BURST,
            at: now,
            hold: None,
            last: HashMap::new(),
        }
    }

    pub(super) fn take(&mut self, now: Instant, method: &str) -> Option<Duration> {
        if let Some(hold) = self.hold {
            if hold > now {
                return Some(hold - now);
            }
            self.hold = None;
        }
        let since = now.saturating_duration_since(self.at);
        self.tokens = (self.tokens + since.as_secs_f64() / EVERY.as_secs_f64()).min(BURST);
        self.at = now;
        let kind = spacing(method);
        if let Some((kind, gap)) = kind
            && let Some(last) = self.last.get(kind)
            && *last + gap > now
        {
            return Some(*last + gap - now);
        }
        if self.tokens < 1.0 {
            return Some(EVERY.mul_f64(1.0 - self.tokens));
        }
        self.tokens -= 1.0;
        if let Some((kind, _)) = kind {
            self.last.insert(kind, now);
        }
        None
    }

    pub(super) fn hold(&mut self, until: Instant) {
        self.hold = Some(self.hold.map_or(until, |hold| hold.max(until)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bursts_of_four_then_one_per_400_ms() {
        let start = Instant::now();
        let mut bucket = Bucket::new(start);
        for _ in 0..4 {
            assert_eq!(bucket.take(start, "chat.postMessage"), None);
        }
        let wait = bucket.take(start, "chat.postMessage").unwrap();
        assert_eq!(wait, Duration::from_millis(400));
        assert_eq!(
            bucket.take(start + Duration::from_millis(400), "chat.postMessage"),
            None
        );
        assert!(
            bucket
                .take(start + Duration::from_millis(500), "users.info")
                .is_some()
        );
        let later = start + Duration::from_mins(1);
        for _ in 0..4 {
            assert_eq!(bucket.take(later, "reactions.add"), None);
        }
        assert!(bucket.take(later, "reactions.add").is_some());
    }

    #[test]
    fn history_and_replies_keep_apart_and_slow_methods_more() {
        let start = Instant::now();
        let mut bucket = Bucket::new(start);
        assert_eq!(bucket.take(start, "conversations.history"), None);
        assert_eq!(
            bucket.take(start, "conversations.replies"),
            Some(Duration::from_millis(1200))
        );
        assert_eq!(bucket.take(start, "chat.postMessage"), None);
        let next = start + Duration::from_millis(1200);
        assert_eq!(bucket.take(next, "conversations.replies"), None);
        assert_eq!(bucket.take(next, "emoji.list"), None);
        assert_eq!(
            bucket.take(next + Duration::from_secs(2), "emoji.list"),
            Some(Duration::from_secs(1))
        );
        assert_eq!(
            bucket.take(next + Duration::from_secs(2), "conversations.list"),
            None
        );
    }

    #[test]
    fn nothing_goes_while_slack_said_to_wait() {
        let start = Instant::now();
        let mut bucket = Bucket::new(start);
        bucket.hold(start + Duration::from_secs(30));
        bucket.hold(start + Duration::from_secs(10));
        assert_eq!(
            bucket.take(start + Duration::from_secs(5), "auth.test"),
            Some(Duration::from_secs(25))
        );
        assert_eq!(
            bucket.take(start + Duration::from_secs(30), "auth.test"),
            None
        );
    }
}
