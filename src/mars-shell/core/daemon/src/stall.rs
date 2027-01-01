use std::future::Future;
use std::pin::Pin;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::thread;
use std::time::{Duration, Instant};

static TASK_NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static RUNNING: Running = Mutex::new(None);

type Running = Mutex<Option<RunningPoll>>;

#[derive(Clone, Copy, PartialEq, Eq)]
struct RunningPoll {
    slot: usize,
    since: Instant,
}

fn in_poll(running: &Running) -> MutexGuard<'_, Option<RunningPoll>> {
    running.lock().unwrap_or_else(PoisonError::into_inner)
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
    running: &'static Running,
    slot: usize,
    inner: Pin<Box<F>>,
}

fn watched<F: Future>(running: &'static Running, name: &str, inner: F) -> Watched<F> {
    Watched {
        running,
        slot: slot(name),
        inner: Box::pin(inner),
    }
}

impl<F: Future> Future for Watched<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<F::Output> {
        let now = RunningPoll {
            slot: self.slot,
            since: Instant::now(),
        };
        let outer = in_poll(self.running).replace(now);
        let _restore = RestoreOnDrop {
            running: self.running,
            outer,
        };
        self.inner.as_mut().poll(cx)
    }
}

struct RestoreOnDrop {
    running: &'static Running,
    outer: Option<RunningPoll>,
}

impl Drop for RestoreOnDrop {
    fn drop(&mut self) {
        *in_poll(self.running) = self.outer;
    }
}

pub fn spawn<F>(name: &str, future: F) -> tokio::task::JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    tokio::spawn(watched(&RUNNING, name, future))
}

pub fn start_checker(every: Duration, limit: Duration) {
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
        let Some(now) = *in_poll(&RUNNING) else {
            continue;
        };
        if reported == Some(now) {
            continue;
        }
        let held = now.since.elapsed();
        if held > limit {
            reported = Some(now);
            let names = TASK_NAMES.lock().unwrap_or_else(PoisonError::into_inner);
            let name = names.get(now.slot).map_or("", String::as_str);
            log::warn!(
                "module {name} has held the loop for {} ms",
                held.as_millis()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::task::Waker;

    use super::*;

    #[test]
    fn a_poll_inside_another_gives_the_clock_back_to_the_outer_one() {
        static POLLS: Running = Mutex::new(None);
        let now = || *in_poll(&POLLS);
        let nested = watched(&POLLS, "outer", async {
            let outer = now();
            let inner = watched(&POLLS, "inner", async { now() }).await;
            (outer, inner, now())
        });
        let Poll::Ready((outer, inner, after)) =
            pin!(nested).poll(&mut Context::from_waker(Waker::noop()))
        else {
            panic!("nothing in it waits");
        };

        assert!(outer.is_some() && inner.is_some() && inner != outer);
        assert!(after == outer);
        assert!(now().is_none());
    }
}
