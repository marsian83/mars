use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::PoisonError;
use std::thread;
use std::time::Duration;
use std::time::Instant;

#[derive(Default)]
struct Watch {
    due: Option<Instant>,
    stopped: bool,
}

struct Shared {
    watch: Mutex<Watch>,
    woken: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Watch> {
        self.watch.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct StallGuard {
    shared: Arc<Shared>,
    limit: Duration,
}

impl StallGuard {
    pub fn start(limit: Duration, on_stall: impl FnOnce() + Send + 'static) -> StallGuard {
        let shared = Arc::new(Shared {
            watch: Mutex::new(Watch::default()),
            woken: Condvar::new(),
        });
        let watched = Arc::clone(&shared);
        thread::spawn(move || {
            if wait_for_stall(&watched) {
                on_stall();
            }
        });
        StallGuard { shared, limit }
    }

    pub fn feed(&self) {
        self.shared.lock().due = Some(Instant::now() + self.limit);
        self.shared.woken.notify_one();
    }

    pub fn disarm(&self) {
        if self.shared.lock().due.take().is_some() {
            self.shared.woken.notify_one();
        }
    }
}

impl Drop for StallGuard {
    fn drop(&mut self) {
        let mut watch = self.shared.lock();
        if thread::panicking() {
            watch.due = Some(Instant::now());
        } else {
            watch.stopped = true;
        }
        drop(watch);
        self.shared.woken.notify_one();
    }
}

fn wait_for_stall(shared: &Shared) -> bool {
    let mut watch = shared.lock();
    loop {
        if watch.stopped {
            return false;
        }
        watch = match watch.due {
            None => shared
                .woken
                .wait(watch)
                .unwrap_or_else(PoisonError::into_inner),
            Some(due) => {
                let now = Instant::now();
                if now >= due {
                    return true;
                }
                shared
                    .woken
                    .wait_timeout(watch, due - now)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    const LIMIT: Duration = Duration::from_millis(60);
    const LONGER_THAN_LIMIT: Duration = Duration::from_millis(300);

    fn guard() -> (StallGuard, mpsc::Receiver<()>) {
        let (stalled, heard) = mpsc::channel();
        let guard = StallGuard::start(LIMIT, move || {
            stalled.send(()).ok();
        });
        (guard, heard)
    }

    #[test]
    fn a_guard_that_is_not_fed_fires() {
        let (guard, heard) = guard();
        guard.feed();
        assert!(heard.recv_timeout(LONGER_THAN_LIMIT).is_ok());
    }

    #[test]
    fn a_fed_guard_stays_quiet() {
        let (guard, heard) = guard();
        for _ in 0..10 {
            guard.feed();
            assert!(heard.recv_timeout(LIMIT / 3).is_err());
        }
    }

    #[test]
    fn a_disarmed_or_dropped_guard_never_fires() {
        let (guard, heard) = guard();
        guard.feed();
        guard.disarm();
        assert!(heard.recv_timeout(LONGER_THAN_LIMIT).is_err());
        guard.feed();
        drop(guard);
        assert!(heard.recv_timeout(LONGER_THAN_LIMIT).is_err());
    }

    #[test]
    fn a_guard_dropped_by_a_panicking_thread_fires_even_disarmed() {
        let (guard, heard) = guard();
        guard.disarm();
        let panicked = thread::spawn(move || {
            let _owned = guard;
            panic!("the loop broke");
        })
        .join();
        assert!(panicked.is_err());
        assert!(heard.recv_timeout(LONGER_THAN_LIMIT).is_ok());
    }
}
