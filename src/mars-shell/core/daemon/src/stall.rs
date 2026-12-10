use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::task::{Context, Poll};
use std::thread;
use std::time::{Duration, Instant};

static TASK_NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static RUNNING_SLOT: AtomicUsize = AtomicUsize::new(NO_SLOT);
static RUNNING_SINCE_NS: AtomicU64 = AtomicU64::new(0);
static EPOCH: OnceLock<Instant> = OnceLock::new();

const NO_SLOT: usize = usize::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
struct RunningPoll {
    slot: usize,
    since_ns: u64,
}

fn now_ns() -> u64 {
    let elapsed = EPOCH.get_or_init(Instant::now).elapsed().as_nanos();
    u64::try_from(elapsed).unwrap_or(u64::MAX)
}

fn slot(name: &str) -> usize {
    let mut names = TASK_NAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(slot) = names.iter().position(|known| known == name) {
        return slot;
    }
    names.push(name.to_string());
    names.len() - 1
}

struct Watched<F> {
    slot: usize,
    inner: Pin<Box<F>>,
}

fn watched<F: Future>(name: &str, inner: F) -> Watched<F> {
    Watched {
        slot: slot(name),
        inner: Box::pin(inner),
    }
}

impl<F: Future> Future for Watched<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<F::Output> {
        let _outer = RestoreOnDrop(RunningPoll {
            slot: RUNNING_SLOT.swap(self.slot, Ordering::Relaxed),
            since_ns: RUNNING_SINCE_NS.swap(now_ns(), Ordering::Relaxed),
        });
        self.inner.as_mut().poll(cx)
    }
}

struct RestoreOnDrop(RunningPoll);

impl Drop for RestoreOnDrop {
    fn drop(&mut self) {
        RUNNING_SLOT.store(self.0.slot, Ordering::Relaxed);
        RUNNING_SINCE_NS.store(self.0.since_ns, Ordering::Relaxed);
    }
}

pub fn spawn<F>(name: &str, future: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    tokio::spawn(watched(name, future))
}

pub fn start_checker(every: Duration, limit: Duration) {
    now_ns();
    let started = thread::Builder::new()
        .name("mars-core-stall".into())
        .spawn(move || check_forever(every, limit));
    if let Err(error) = started {
        log::warn!("no stall checker: {error}");
    }
}

fn check_forever(every: Duration, limit: Duration) {
    let mut reported = None;
    loop {
        thread::sleep(every);
        let running = RunningPoll {
            slot: RUNNING_SLOT.load(Ordering::Relaxed),
            since_ns: RUNNING_SINCE_NS.load(Ordering::Relaxed),
        };
        if running.slot == NO_SLOT || reported == Some(running) {
            continue;
        }
        let held = Duration::from_nanos(now_ns().saturating_sub(running.since_ns));
        if held > limit {
            reported = Some(running);
            let names = TASK_NAMES.lock().unwrap_or_else(PoisonError::into_inner);
            let name = names.get(running.slot).map_or("", String::as_str);
            log::warn!(
                "module {name} has held the loop for {} ms",
                held.as_millis()
            );
        }
    }
}
