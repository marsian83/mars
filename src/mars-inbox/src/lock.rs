use std::sync::Mutex;
use std::sync::MutexGuard;

pub(crate) fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .expect("no thread panics while holding an inbox lock")
}
