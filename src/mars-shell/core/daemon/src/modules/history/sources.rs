use std::io;

use super::blocked::{CHECK_PASSED, PACMAN_LOCK, TROUBLE, UNDO_MISSING, UNDONE, UNDONE_NEW};
use super::history_file::FILE_NAME;
use super::places::Places;
use crate::util::state_file_watch::StateFileWatch;

pub(super) struct Sources {
    history: StateFileWatch,
    undone: StateFileWatch,
    undone_new: StateFileWatch,
    undo_missing: StateFileWatch,
    pacman_lock: StateFileWatch,
    trouble: StateFileWatch,
    check_passed: StateFileWatch,
}

impl Sources {
    pub(super) fn watching(places: &Places) -> io::Result<Sources> {
        Ok(Sources {
            history: StateFileWatch::new(places.boot_state(), FILE_NAME)?,
            undone: StateFileWatch::new(places.boot_state(), UNDONE)?,
            undone_new: StateFileWatch::new(places.boot_state(), UNDONE_NEW)?,
            undo_missing: StateFileWatch::new(places.boot_state(), UNDO_MISSING)?,
            pacman_lock: StateFileWatch::new(places.pacman_db(), PACMAN_LOCK)?,
            trouble: StateFileWatch::new(places.run_state(), TROUBLE)?,
            check_passed: StateFileWatch::new(places.run_state(), CHECK_PASSED)?,
        })
    }

    pub(super) async fn changed(&mut self) -> io::Result<()> {
        tokio::select! {
            changed = self.history.changed() => changed,
            changed = self.undone.changed() => changed,
            changed = self.undone_new.changed() => changed,
            changed = self.undo_missing.changed() => changed,
            changed = self.pacman_lock.changed() => changed,
            changed = self.trouble.changed() => changed,
            changed = self.check_passed.changed() => changed,
        }
    }
}
