use std::sync::{Mutex, MutexGuard};

pub fn held_or_restart<'lock, T>(lock: &'lock Mutex<T>, what: &str) -> MutexGuard<'lock, T> {
    lock.lock().unwrap_or_else(|_| {
        log::error!(
            "the lock on {what} is poisoned: code panicked while holding it; exiting so systemd starts a clean core"
        );
        crate::hang_up::on_all_but_files_and_folders();
        std::process::exit(crate::EXIT_PANICKED)
    })
}
