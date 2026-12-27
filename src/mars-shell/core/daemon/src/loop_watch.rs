use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use tokio::sync::Notify;

use crate::stall;

const FIRST_WAITS_IN_LIMIT: u32 = 3;
const SHORT_WAITS_IN_LIMIT: u32 = 10;
const SHORT_WAITS: u32 = 5;

#[derive(Default)]
struct SignOfLife {
    asked: Notify,
    given: AtomicBool,
}

pub(super) fn start(limit: Duration, on_hang: impl Fn() + Send + 'static) {
    let sign = Arc::new(SignOfLife::default());
    let giving = Arc::clone(&sign);
    stall::spawn("watchdog", async move { giving.give_when_asked().await });
    thread::Builder::new()
        .name("mars-core-watch".into())
        .spawn(move || {
            loop {
                if sign.is_missing(limit, thread::sleep) {
                    on_hang();
                }
            }
        })
        .expect("a thread to watch the loop");
}

impl SignOfLife {
    async fn give_when_asked(&self) {
        loop {
            self.asked.notified().await;
            self.given.store(true, Ordering::Relaxed);
        }
    }

    fn is_missing(&self, limit: Duration, mut wait: impl FnMut(Duration)) -> bool {
        self.given.store(false, Ordering::Relaxed);
        self.asked.notify_one();
        wait(limit / FIRST_WAITS_IN_LIMIT);
        for _ in 0..SHORT_WAITS {
            if self.given.load(Ordering::Relaxed) {
                return false;
            }
            wait(limit / SHORT_WAITS_IN_LIMIT);
        }
        !self.given.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(15);

    #[test]
    fn whichever_wait_a_freeze_uses_up_the_loop_still_has_half_the_limit_to_answer() {
        let mut waits = Vec::new();
        assert!(SignOfLife::default().is_missing(LIMIT, |wait| waits.push(wait)));
        let longest = waits.iter().max().copied().unwrap_or_default();
        let in_all: Duration = waits.iter().sum();
        assert!(in_all >= longest + LIMIT / 2, "{waits:?}");
        assert!(in_all <= LIMIT, "{waits:?}");
    }

    #[test]
    fn an_answer_during_any_wait_counts() {
        for answered_in in 1..=SHORT_WAITS + 1 {
            let sign = SignOfLife::default();
            let mut waited = 0;
            let missing = sign.is_missing(LIMIT, |_| {
                waited += 1;
                if waited == answered_in {
                    sign.given.store(true, Ordering::Relaxed);
                }
            });
            assert!(!missing, "answered in wait {answered_in}");
            assert_eq!(waited, answered_in);
        }
    }
}
