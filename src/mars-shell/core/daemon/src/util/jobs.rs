use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use tokio::task::AbortHandle;

#[derive(Default)]
pub struct StopOnDrop {
    stop: Arc<AtomicBool>,
    tasks: Vec<AbortHandle>,
}

impl StopOnDrop {
    #[must_use]
    pub fn flag(&self) -> StopFlag {
        StopFlag(Arc::clone(&self.stop))
    }

    pub fn owns(&mut self, task: AbortHandle) {
        self.tasks.push(task);
    }
}

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for task in &self.tasks {
            task.abort();
        }
    }
}

#[derive(Clone, Default)]
pub struct StopFlag(Arc<AtomicBool>);

impl StopFlag {
    #[must_use]
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Default)]
pub struct PauseGate(Arc<(Mutex<bool>, Condvar)>);

impl PauseGate {
    pub fn pause(&self) {
        *self.paused() = true;
    }

    pub fn resume(&self) {
        *self.paused() = false;
        self.0.1.notify_all();
    }

    #[must_use]
    pub fn is_paused(&self) -> bool {
        *self.paused()
    }

    pub fn wake(&self) {
        let _no_check_of_the_stop_flag_under_way = self.paused();
        self.0.1.notify_all();
    }

    pub fn wait_while_paused(&self, stop: &StopFlag) {
        let paused = self.paused();
        let _released = self
            .0
            .1
            .wait_while(paused, |paused| *paused && !stop.is_set())
            .unwrap_or_else(PoisonError::into_inner);
    }

    fn paused(&self) -> MutexGuard<'_, bool> {
        self.0.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
