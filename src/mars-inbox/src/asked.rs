use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::lock::lock;

const ASK_AGAIN: Duration = Duration::from_mins(5);

#[derive(Default)]
pub(crate) struct Asked(Mutex<HashMap<String, Option<Instant>>>);

impl Asked {
    pub(crate) fn begin(&self, what: &str, now: Instant) -> bool {
        let mut asked = lock(&self.0);
        let waits = asked.get(what).is_some_and(|failed| {
            failed.is_none_or(|at| now.saturating_duration_since(at) < ASK_AGAIN)
        });
        if !waits {
            asked.insert(what.to_string(), None);
        }
        !waits
    }

    pub(crate) fn ended(&self, what: &str, came: bool, now: Instant) {
        let mut asked = lock(&self.0);
        if came {
            asked.remove(what);
        } else {
            asked.insert(what.to_string(), Some(now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_asked_for_once_at_a_time_and_again_a_while_after_it_failed() {
        let asked = Asked::default();
        let start = Instant::now();
        assert!(asked.begin("U1", start));
        let failed = start + ASK_AGAIN * 2;
        assert!(!asked.begin("U1", failed), "still being fetched");
        assert!(asked.begin("U2", failed));
        asked.ended("U1", false, failed);
        assert!(!asked.begin("U1", failed + ASK_AGAIN / 2));
        assert!(asked.begin("U1", failed + ASK_AGAIN));
        asked.ended("U1", true, failed + ASK_AGAIN);
        assert!(asked.begin("U1", failed + ASK_AGAIN), "its file is gone");
    }
}
