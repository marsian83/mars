use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::util::wire_path::StoredPath;

const RATE_SPAN: Duration = Duration::from_secs(3);
const NO_ETA_BEFORE: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Progress {
    items_done: AtomicU64,
    bytes_done: AtomicU64,
    items_total: AtomicU64,
    bytes_total: AtomicU64,
    current: Mutex<Option<String>>,
    arriving: Mutex<Option<Arriving>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Arriving {
    pub folder: PathBuf,
    pub name: String,
    pub merging: bool,
    pub total: u64,
    base: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Mirror {
    items_done: u64,
    bytes_done: u64,
    items_total: u64,
    bytes_total: u64,
    current: Option<String>,
    arriving: Option<MirroredArrival>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct MirroredArrival {
    folder: StoredPath,
    name: String,
    merging: bool,
    total: u64,
    base: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Snapshot {
    pub items_done: u64,
    pub bytes_done: u64,
    pub totals: Option<Totals>,
    pub current: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Totals {
    pub items: u64,
    pub bytes: u64,
}

impl std::ops::Add for Totals {
    type Output = Totals;

    fn add(self, other: Totals) -> Totals {
        Totals {
            items: self.items + other.items,
            bytes: self.bytes + other.bytes,
        }
    }
}

impl Totals {
    #[must_use]
    pub(super) fn less(self, counted: Totals) -> Totals {
        Totals {
            items: self.items.saturating_sub(counted.items),
            bytes: self.bytes.saturating_sub(counted.bytes),
        }
    }
}

impl Snapshot {
    #[must_use]
    pub(super) fn fraction(&self) -> Option<f64> {
        let totals = self.totals?;
        let (done, total) = if totals.bytes > 0 {
            (self.bytes_done, totals.bytes)
        } else {
            (self.items_done, totals.items)
        };
        if total == 0 {
            return Some(1.0);
        }
        Some(done.min(total) as f64 / total as f64)
    }
}

impl Progress {
    pub(super) fn set_totals(&self, totals: Totals) {
        self.items_total.store(totals.items, Ordering::Relaxed);
        self.bytes_total.store(totals.bytes, Ordering::Relaxed);
    }

    #[must_use]
    pub(super) fn left(&self) -> Totals {
        let left = |total: &AtomicU64, done: &AtomicU64| {
            let done = done.load(Ordering::Relaxed);
            total.load(Ordering::Relaxed).saturating_sub(done)
        };
        Totals {
            items: left(&self.items_total, &self.items_done),
            bytes: left(&self.bytes_total, &self.bytes_done),
        }
    }

    pub(super) fn add_to_totals(&self, more: Totals) {
        self.items_total.fetch_add(more.items, Ordering::Relaxed);
        self.bytes_total.fetch_add(more.bytes, Ordering::Relaxed);
    }

    pub(super) fn add_bytes(&self, bytes: u64) {
        self.bytes_done.fetch_add(bytes, Ordering::Relaxed);
    }

    pub(super) fn add_item(&self) {
        self.items_done.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn settle(&self, finished: Totals) {
        self.items_done.store(finished.items, Ordering::Relaxed);
        self.bytes_done.store(finished.bytes, Ordering::Relaxed);
    }

    pub(super) fn set_current(&self, name: Option<String>) {
        *self.current_lock() = name;
    }

    pub(super) fn set_arriving(&self, folder: PathBuf, name: String, merging: bool, total: u64) {
        let base = self.bytes_done.load(Ordering::Relaxed);
        *self.arriving_lock() = Some(Arriving {
            folder,
            name,
            merging,
            total,
            base,
        });
    }

    pub(super) fn clear_arriving(&self) {
        *self.arriving_lock() = None;
    }

    #[must_use]
    pub(super) fn arriving(&self) -> Option<(Arriving, f64)> {
        let arriving = self.arriving_lock().clone()?;
        let done = self
            .bytes_done
            .load(Ordering::Relaxed)
            .saturating_sub(arriving.base);
        let fraction = if arriving.total == 0 {
            0.0
        } else {
            done.min(arriving.total) as f64 / arriving.total as f64
        };
        Some((arriving, fraction))
    }

    #[must_use]
    pub(super) fn mirror(&self) -> Mirror {
        let arriving = self
            .arriving_lock()
            .clone()
            .map(|arriving| MirroredArrival {
                folder: StoredPath::from(arriving.folder.as_path()),
                name: arriving.name,
                merging: arriving.merging,
                total: arriving.total,
                base: arriving.base,
            });
        Mirror {
            items_done: self.items_done.load(Ordering::Relaxed),
            bytes_done: self.bytes_done.load(Ordering::Relaxed),
            items_total: self.items_total.load(Ordering::Relaxed),
            bytes_total: self.bytes_total.load(Ordering::Relaxed),
            current: self.current_lock().clone(),
            arriving,
        }
    }

    pub(super) fn copy_from(&self, mirror: Mirror) {
        self.items_done.store(mirror.items_done, Ordering::Relaxed);
        self.bytes_done.store(mirror.bytes_done, Ordering::Relaxed);
        self.items_total
            .store(mirror.items_total, Ordering::Relaxed);
        self.bytes_total
            .store(mirror.bytes_total, Ordering::Relaxed);
        *self.current_lock() = mirror.current;
        *self.arriving_lock() = mirror.arriving.map(|arriving| Arriving {
            folder: PathBuf::from(arriving.folder),
            name: arriving.name,
            merging: arriving.merging,
            total: arriving.total,
            base: arriving.base,
        });
    }

    fn current_lock(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn arriving_lock(&self) -> std::sync::MutexGuard<'_, Option<Arriving>> {
        self.arriving.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub(super) fn snapshot(&self, scanned: bool) -> Snapshot {
        let totals = scanned.then(|| Totals {
            items: self.items_total.load(Ordering::Relaxed),
            bytes: self.bytes_total.load(Ordering::Relaxed),
        });
        Snapshot {
            items_done: self.items_done.load(Ordering::Relaxed),
            bytes_done: self.bytes_done.load(Ordering::Relaxed),
            totals,
            current: self.current_lock().clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Rate {
    bytes_per_second: Option<f64>,
    last_bytes: u64,
    last_at: Instant,
    running_since: Instant,
    last_change: Instant,
}

impl Rate {
    #[must_use]
    pub(super) fn starting(now: Instant, bytes: u64) -> Rate {
        Rate {
            bytes_per_second: None,
            last_bytes: bytes,
            last_at: now,
            running_since: now,
            last_change: now,
        }
    }

    pub(super) fn note(&mut self, bytes: u64, now: Instant) {
        let elapsed = now.saturating_duration_since(self.last_at);
        if elapsed.is_zero() {
            return;
        }
        let moved = bytes.saturating_sub(self.last_bytes);
        if moved > 0 {
            self.last_change = now;
        }
        let instant = moved as f64 / elapsed.as_secs_f64();
        let weight = 1.0 - (-elapsed.as_secs_f64() / RATE_SPAN.as_secs_f64()).exp();
        self.bytes_per_second = Some(match self.bytes_per_second {
            Some(rate) => rate + weight * (instant - rate),
            None => instant,
        });
        self.last_bytes = bytes;
        self.last_at = now;
    }

    #[must_use]
    pub(super) fn bytes_per_second(&self) -> Option<f64> {
        self.bytes_per_second
    }

    #[must_use]
    pub(super) fn idle_for(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.last_change)
    }

    #[must_use]
    pub(super) fn eta(&self, bytes_left: u64, now: Instant) -> Option<Duration> {
        if now.saturating_duration_since(self.running_since) < NO_ETA_BEFORE {
            return None;
        }
        let rate = self.bytes_per_second.filter(|rate| *rate > 1.0)?;
        Some(Duration::from_secs_f64(bytes_left as f64 / rate))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rate_settles_towards_the_steady_speed_and_eta_waits_two_seconds() {
        let start = Instant::now();
        let mut rate = Rate::starting(start, 0);
        let mut bytes = 0;
        let mut eta_seen = Vec::new();
        for step in 1..=40_u32 {
            bytes += 25_000;
            let now = start + Duration::from_millis(u64::from(step) * 250);
            rate.note(bytes, now);
            eta_seen.push(rate.eta(1_000_000, now).is_some());
        }
        let speed = rate.bytes_per_second().unwrap();
        assert!((speed - 100_000.0).abs() < 1.0, "{speed}");
        assert!(!eta_seen[6], "no eta before two seconds");
        assert!(eta_seen[8]);
    }

    #[test]
    fn a_rate_with_no_progress_counts_idle_time() {
        let start = Instant::now();
        let mut rate = Rate::starting(start, 10);
        rate.note(10, start + Duration::from_secs(20));
        assert_eq!(
            rate.idle_for(start + Duration::from_secs(20)),
            Duration::from_secs(20)
        );
    }

    #[test]
    fn the_fraction_follows_bytes_and_falls_back_to_items() {
        let mut snapshot = Snapshot {
            items_done: 1,
            bytes_done: 50,
            totals: Some(Totals {
                items: 4,
                bytes: 200,
            }),
            current: None,
        };
        assert!((snapshot.fraction().unwrap() - 0.25).abs() < 1e-9);
        snapshot.totals = Some(Totals { items: 4, bytes: 0 });
        assert!((snapshot.fraction().unwrap() - 0.25).abs() < 1e-9);
        snapshot.totals = None;
        assert_eq!(snapshot.fraction(), None);
    }
}
